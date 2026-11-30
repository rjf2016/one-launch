use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ol_formats::latest_yml::{self, Yaml};
use ol_services::updates::check::{is_newer, read_version};
use ol_services::updates::manifest::{
    ManifestFile, RefusalReason, ReleaseKey, Verified, canonical_payload, open_held,
    sha512_of_open, verify_manifest,
};
use ol_services::updates::release_keys::RELEASE_KEYS;

use crate::{installer, spawn};

pub mod publish;

pub const SIGN_USAGE: &str = "usage: cargo xtask sign-manifest --installer <setup.exe> --manifest <latest.yml> --built-sha512 <base64> --key <primary key file> --openssl <full path of openssl.exe>";
pub const VERIFY_USAGE: &str =
    "usage: cargo xtask verify-manifest --installer <setup.exe> --manifest <latest.yml>";
pub const TAG_USAGE: &str = "usage: cargo xtask verify-tag --tag <tag> --published <tag>";
const SIGNED_NAME: &str = "latest.signed.yml";
const MISMATCH: &str =
    "latest.yml does not describe this installer: rebuild the release; do not sign it";
const NO_OPENSSL: &str = "there is no openssl.exe at the path given to --openssl: name the openssl.exe of OpenSSL 3 or newer by its full path; a recent Git for Windows ships one under its usr\\bin";
const PAYLOAD_SWAPPED: &str = "the payload file changed before openssl could read it: another program wrote to the scratch folder; nothing was signed";

#[derive(Debug)]
pub struct SignOptions {
    pub installer: PathBuf,
    pub manifest: PathBuf,
    pub built_sha512: String,
    pub key: PathBuf,
    pub openssl: PathBuf,
}

pub fn sign_options(args: &[String]) -> Result<SignOptions> {
    let options = options(
        args,
        &[
            "--installer",
            "--manifest",
            "--built-sha512",
            "--key",
            "--openssl",
        ],
        &[],
        SIGN_USAGE,
    )?;
    let openssl = PathBuf::from(&options["--openssl"]);
    openssl_program(&openssl)?;
    Ok(SignOptions {
        installer: PathBuf::from(&options["--installer"]),
        manifest: PathBuf::from(&options["--manifest"]),
        built_sha512: options["--built-sha512"].trim().to_owned(),
        key: PathBuf::from(&options["--key"]),
        openssl,
    })
}

pub fn sign_command(args: &[String]) -> Result<()> {
    let options = sign_options(args)?;
    let signed = sign_manifest(
        &options.installer,
        &options.manifest,
        &options.built_sha512,
        RELEASE_KEYS,
        |payload| openssl_sign(&options.openssl, &options.key, payload),
    )?;
    println!(
        "signed by key {}: wrote {}",
        signed.verified.key_id,
        signed.path.display()
    );
    Ok(())
}

pub fn verify_command(args: &[String]) -> Result<()> {
    let options = options(args, &["--installer", "--manifest"], &[], VERIFY_USAGE)?;
    let verified = verify(
        Path::new(&options["--installer"]),
        Path::new(&options["--manifest"]),
        RELEASE_KEYS,
    )?;
    println!("ok: {} signed by {}", verified.version, verified.key_id);
    Ok(())
}

pub fn tag_command(args: &[String]) -> Result<()> {
    let options = options(args, &["--tag", "--published"], &[], TAG_USAGE)?;
    let line = verify_tag(
        &installer::app_version()?,
        &options["--tag"],
        &options["--published"],
    )?;
    println!("ok: {line}");
    Ok(())
}

pub fn verify_tag(version: &str, tag: &str, published: &str) -> Result<String> {
    if tag != format!("v{version}") {
        bail!("the tag is {tag:?}, but this workspace builds {version}: push the tag v{version}");
    }
    let candidate = read_version(version).with_context(|| {
        format!("this workspace's version {version} is not one the app's updater reads")
    })?;
    let Some(published) = read_version(published) else {
        bail!(
            "the published release's tag {published:?} is not a version the app's updater reads, so {candidate} cannot be held against it"
        );
    };
    if !is_newer(&candidate, &published) {
        bail!(
            "{candidate} is not above the published {published}: installed copies on {published} would not take it as an update"
        );
    }
    Ok(format!("{candidate} is above the published {published}"))
}

fn options(
    args: &[String],
    required: &[&str],
    optional: &[&str],
    usage: &str,
) -> Result<BTreeMap<String, String>> {
    let mut found = BTreeMap::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, value.to_owned()),
            None => (
                arg.as_str(),
                rest.next().with_context(|| usage.to_owned())?.clone(),
            ),
        };
        let known = required.contains(&name) || optional.contains(&name);
        if !known || value.is_empty() || found.insert(name.to_owned(), value).is_some() {
            bail!("{usage}");
        }
    }
    if required.iter().any(|name| !found.contains_key(*name)) {
        bail!("{usage}");
    }
    Ok(found)
}

#[derive(Debug)]
pub struct Unsigned {
    pub text: String,
    pub version: String,
    pub file: ManifestFile,
}

#[derive(Debug)]
pub struct Signed {
    pub path: PathBuf,
    pub verified: Verified,
}

pub fn sign_manifest(
    installer: &Path,
    manifest: &Path,
    built_sha512: &str,
    keys: &[ReleaseKey<'_>],
    sign: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
) -> Result<Signed> {
    let out = output_path(manifest)?;
    let measured = measure(installer)?;
    if measured.sha512 != built_sha512 {
        bail!(
            "this is not the installer the build made: it hashes to SHA-512 {}, and the build's log printed {built_sha512}; do not sign it",
            measured.sha512
        );
    }
    let unsigned = prepare(read_text(manifest)?, &measured, keys)?;
    println!("About to sign:");
    println!("  Version  {}", unsigned.version);
    println!("  File     {}", unsigned.file.url);
    println!("  Size     {} bytes", unsigned.file.size);
    println!("  SHA-512  {}", unsigned.file.sha512);
    let signature = sign(canonical_payload(&unsigned.version, &unsigned.file).as_bytes())?;
    let (text, verified) = attribute(&unsigned.text, &signature, keys)?;
    write_beside(&out, &text)?;
    let again = verify_text(&read_text(&out)?, keys)?;
    if again != verified || again.file != measured {
        bail!(
            "{} does not read back as what was signed; do not upload it",
            out.display()
        );
    }
    Ok(Signed {
        path: out,
        verified,
    })
}

// A rename replaces the name alone, so a signed copy that is a hard link to the input never writes through to it.
fn write_beside(out: &Path, text: &str) -> Result<()> {
    let mut name = out.as_os_str().to_owned();
    name.push(".partial");
    let partial = PathBuf::from(name);
    match fs::remove_file(&partial) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("could not remove {}", partial.display()));
        }
        _ => {}
    }
    let written = File::options()
        .write(true)
        .create_new(true)
        .open(&partial)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&partial, out));
    if let Err(error) = written {
        let _ = fs::remove_file(&partial);
        return Err(error).with_context(|| format!("could not write {}", out.display()));
    }
    Ok(())
}

pub fn verify(installer: &Path, manifest: &Path, keys: &[ReleaseKey<'_>]) -> Result<Verified> {
    let verified = verify_text(&read_text(manifest)?, keys)?;
    let measured = measure(installer)?;
    named_for(&verified.version, &measured)?;
    if verified.file != measured {
        bail!("latest.yml does not describe this installer: its name, size or SHA-512 differ");
    }
    Ok(verified)
}

pub fn output_path(manifest: &Path) -> Result<PathBuf> {
    let named = manifest
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(SIGNED_NAME));
    if named {
        bail!(
            "the manifest to sign is named {SIGNED_NAME}, which is where the signed copy goes; give the unsigned latest.yml"
        );
    }
    let dir = manifest
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let out = dir.join(SIGNED_NAME);
    if let (Ok(a), Ok(b)) = (fs::canonicalize(manifest), fs::canonicalize(&out))
        && a == b
    {
        bail!(
            "{} is the manifest itself; nothing was written",
            out.display()
        );
    }
    Ok(out)
}

pub fn measure(installer: &Path) -> Result<ManifestFile> {
    let url = installer
        .file_name()
        .and_then(|name| name.to_str())
        .with_context(|| format!("{} has no plain file name", installer.display()))?
        .to_owned();
    let mut file =
        open_held(installer).with_context(|| format!("could not open {}", installer.display()))?;
    let size = file.metadata()?.len();
    let sha512 = sha512_of_open(&mut file)
        .with_context(|| format!("could not read {}", installer.display()))?;
    Ok(ManifestFile { url, sha512, size })
}

fn read_text(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| {
            file.take(latest_yml::MAX_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .with_context(|| format!("could not read {}", path.display()))?;
    String::from_utf8(bytes).with_context(|| format!("{} is not UTF-8 text", path.display()))
}

fn parse(text: &str) -> Result<Yaml> {
    latest_yml::read(text.as_bytes()).map_err(|error| anyhow!("latest.yml does not read: {error}"))
}

pub fn prepare(text: String, measured: &ManifestFile, keys: &[ReleaseKey<'_>]) -> Result<Unsigned> {
    let yaml = parse(&text)?;
    if yaml.get("signature").is_some() || yaml.get("keyId").is_some() {
        bail!("latest.yml is already signed; a signed manifest is never signed again");
    }
    let entry = match yaml.get("files") {
        Some(Yaml::List(files)) if files.len() == 1 => &files[0],
        _ => bail!("latest.yml must list exactly one file"),
    };
    match verify_manifest(&yaml, keys) {
        Err(refusal) if refusal.reason == RefusalReason::Unsigned => {}
        Err(refusal) => bail!(
            "the app would refuse this latest.yml ({}): {}",
            refusal.reason.as_str(),
            refusal.detail
        ),
        Ok(_) => bail!("latest.yml is already signed; a signed manifest is never signed again"),
    }
    let text_of = |value: Option<&Yaml>| match value {
        Some(Yaml::Text(text)) => Ok(text.clone()),
        _ => Err(anyhow!("latest.yml lacks a field the app's check needs")),
    };
    let version = text_of(yaml.get("version"))?;
    let size = match entry.get("size") {
        Some(Yaml::Number(written)) => written.parse::<u64>()?,
        _ => bail!("latest.yml lacks a field the app's check needs"),
    };
    let file = ManifestFile {
        url: text_of(entry.get("url"))?,
        sha512: text_of(entry.get("sha512"))?,
        size,
    };
    named_for(&version, measured)?;
    if file != *measured {
        bail!("{MISMATCH}");
    }
    Ok(Unsigned {
        text,
        version,
        file,
    })
}

fn named_for(version: &str, measured: &ManifestFile) -> Result<()> {
    let expected = format!("OneLaunch-{version}-setup.exe");
    if measured.url != expected {
        bail!(
            "latest.yml is for version {version}, but the installer is {}, not {expected}",
            measured.url
        );
    }
    Ok(())
}

pub fn signed_text(text: &str, signature: &str, key_id: &str) -> String {
    let newline = if text.ends_with('\n') { "" } else { "\n" };
    format!("{text}{newline}signature: '{signature}'\nkeyId: '{key_id}'\n")
}

pub fn attribute(
    text: &str,
    signature: &[u8],
    keys: &[ReleaseKey<'_>],
) -> Result<(String, Verified)> {
    if signature.len() != 64 {
        bail!(
            "the signature is {} bytes, not the 64 of an Ed25519 signature; nothing was written",
            signature.len()
        );
    }
    let encoded = STANDARD.encode(signature);
    for key in keys {
        let candidate = signed_text(text, &encoded, key.id);
        if let Ok(verified) = verify_text(&candidate, keys) {
            return Ok((candidate, verified));
        }
    }
    bail!("the signature was not made by a key this app trusts; nothing was written")
}

pub fn verify_text(text: &str, keys: &[ReleaseKey<'_>]) -> Result<Verified> {
    verify_manifest(&parse(text)?, keys).map_err(|refusal| {
        anyhow!(
            "latest.yml is refused ({}): {}",
            refusal.reason.as_str(),
            refusal.detail
        )
    })
}

pub fn openssl_major(version: &str) -> Option<u32> {
    version
        .trim()
        .strip_prefix("OpenSSL ")?
        .split('.')
        .next()?
        .parse()
        .ok()
}

pub fn openssl_program(openssl: &Path) -> Result<()> {
    if !openssl.is_absolute() {
        bail!(
            "--openssl is {}: give the full path of openssl.exe, like C:\\Program Files\\Git\\usr\\bin\\openssl.exe; a bare name or a relative path could start another program, from this tool's own folder before PATH",
            openssl.display()
        );
    }
    if !openssl.is_file() {
        bail!("{NO_OPENSSL}");
    }
    Ok(())
}

pub fn openssl_3(openssl: &Path) -> Result<String> {
    openssl_program(openssl)?;
    let output = spawn::command(openssl)
        .arg("version")
        .output()
        .map_err(|_| anyhow!("{NO_OPENSSL}"))?;
    let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    match openssl_major(&version) {
        Some(major) if major >= 3 && output.status.success() => Ok(version),
        _ => bail!(
            "{} is `{version}`; signing an Ed25519 key needs OpenSSL 3.0 or newer (a recent Git for Windows ships one under its usr\\bin)",
            openssl.display()
        ),
    }
}

pub fn held_payload(path: &Path, payload: &[u8]) -> Result<File> {
    let mut held = open_held(path).with_context(|| format!("could not hold {}", path.display()))?;
    let mut read = Vec::new();
    (&mut held)
        .take(payload.len() as u64 + 1)
        .read_to_end(&mut read)
        .with_context(|| format!("could not read {}", path.display()))?;
    if read != payload {
        bail!("{PAYLOAD_SWAPPED}");
    }
    Ok(held)
}

pub fn openssl_sign(openssl: &Path, key: &Path, payload: &[u8]) -> Result<Vec<u8>> {
    let version = openssl_3(openssl)?;
    println!("openssl  {}", openssl.display());
    println!("         reports {version}");
    let scratch = Scratch::new()?;
    let payload_path = scratch.0.join("payload");
    let signature_path = scratch.0.join("signature");
    fs::write(&payload_path, payload)?;
    let held = held_payload(&payload_path, payload)?;
    println!("openssl asks for the key's passphrase now.");
    let status = spawn::command(openssl)
        .args(["pkeyutl", "-sign", "-inkey"])
        .arg(key)
        .arg("-rawin")
        .arg("-in")
        .arg(&payload_path)
        .arg("-out")
        .arg(&signature_path)
        .status()
        .map_err(|_| anyhow!("{NO_OPENSSL}"))?;
    drop(held);
    if !status.success() {
        bail!(
            "openssl could not sign ({status}): a wrong passphrase, or not an Ed25519 key file; nothing was written"
        );
    }
    fs::read(&signature_path).context("openssl wrote no signature; nothing was written")
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("onelaunch-sign-{}-{nanos}", std::process::id()));
        fs::create_dir(&dir)
            .with_context(|| format!("could not make a scratch folder at {}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests;
