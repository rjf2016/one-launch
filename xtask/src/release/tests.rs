use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use ol_services::updates::manifest::{key_id_of, sha512_of_file};

use super::*;
use crate::installer::feed;
use crate::workspace;

const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const FIXTURE_NAME: &str = "OneLaunch-1.0.0-beta.4-setup.exe";

pub(super) struct TestKey {
    signing: SigningKey,
    id: String,
    spki: String,
}

impl TestKey {
    pub(super) fn new(seed: u8) -> Self {
        let signing = SigningKey::from_bytes(&[seed; 32]);
        let mut der = SPKI_PREFIX.to_vec();
        der.extend_from_slice(signing.verifying_key().as_bytes());
        Self {
            id: key_id_of(&der),
            spki: STANDARD.encode(&der),
            signing,
        }
    }

    pub(super) fn release_key(&self) -> ReleaseKey<'_> {
        ReleaseKey {
            id: &self.id,
            spki: &self.spki,
        }
    }

    pub(super) fn sign(&self, payload: &[u8]) -> Vec<u8> {
        self.signing.sign(payload).to_bytes().to_vec()
    }
}

pub(super) fn scratch(name: &str) -> PathBuf {
    let dir = workspace::root()
        .join("target")
        .join("tmp")
        .join(format!("xtask-release-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixture(name: &str) -> String {
    workspace::read(&format!("testdata/fixtures/updates/{name}")).unwrap()
}

fn field(text: &str, name: &str) -> String {
    text.lines()
        .find_map(|line| line.strip_prefix(name))
        .unwrap()
        .trim_matches('\'')
        .to_owned()
}

fn fixture_file() -> ManifestFile {
    ManifestFile {
        url: FIXTURE_NAME.to_owned(),
        sha512: field(&fixture("latest-unsigned.yml"), "sha512: "),
        size: 50,
    }
}

fn prepared(text: &str, measured: &ManifestFile) -> Result<Unsigned> {
    let key = TestKey::new(1);
    prepare(text.to_owned(), measured, &[key.release_key()])
}

pub(super) fn refusal(result: Result<impl std::fmt::Debug>) -> String {
    format!("{:#}", result.unwrap_err())
}

fn release(dir: &Path, version: &str) -> (PathBuf, PathBuf) {
    let name = format!("OneLaunch-{version}-setup.exe");
    let installer = dir.join(&name);
    fs::write(&installer, format!("the installer of {version}")).unwrap();
    let sha512 = sha512_of_file(&installer).unwrap();
    let size = fs::metadata(&installer).unwrap().len();
    let manifest = dir.join("latest.yml");
    fs::write(
        &manifest,
        feed::latest_yml(version, &name, &sha512, size, "2026-11-28T00:00:00.000Z"),
    )
    .unwrap();
    (installer, manifest)
}

#[test]
fn the_unsigned_fixture_describes_its_installer() {
    let unsigned = prepared(&fixture("latest-unsigned.yml"), &fixture_file()).unwrap();
    assert_eq!(unsigned.version, "1.0.0-beta.4");
    assert_eq!(unsigned.file, fixture_file());
    assert_eq!(unsigned.text, fixture("latest-unsigned.yml"));
}

#[test]
fn a_manifest_already_signed_is_refused() {
    let already = "latest.yml is already signed; a signed manifest is never signed again";
    assert_eq!(
        refusal(prepared(&fixture("latest.yml"), &fixture_file())),
        already
    );
    let only_key = format!("{}keyId: 'placeholder'\n", fixture("latest-unsigned.yml"));
    assert_eq!(refusal(prepared(&only_key, &fixture_file())), already);
    let only_signature = format!(
        "{}signature: 'placeholder'\n",
        fixture("latest-unsigned.yml")
    );
    assert_eq!(refusal(prepared(&only_signature, &fixture_file())), already);
}

#[test]
fn a_manifest_that_does_not_list_exactly_one_file_is_refused() {
    let unsigned = fixture("latest-unsigned.yml");
    let sha512 = field(&unsigned, "sha512: ");
    let two = unsigned.replace(
        "files:\n",
        &format!("files:\n  - url: Other-setup.exe\n    sha512: {sha512}\n    size: 7\n"),
    );
    let none = unsigned
        .lines()
        .filter(|line| !line.starts_with(' '))
        .map(|line| {
            if line == "files:" {
                "files: []\n".to_owned()
            } else {
                format!("{line}\n")
            }
        })
        .collect::<String>();
    for text in [two, none] {
        assert_eq!(
            refusal(prepared(&text, &fixture_file())),
            "latest.yml must list exactly one file"
        );
    }
}

#[test]
fn a_version_that_is_not_the_installers_is_refused() {
    let measured = ManifestFile {
        url: "OneLaunch-1.0.0-beta.5-setup.exe".to_owned(),
        ..fixture_file()
    };
    assert_eq!(
        refusal(prepared(&fixture("latest-unsigned.yml"), &measured)),
        "latest.yml is for version 1.0.0-beta.4, but the installer is OneLaunch-1.0.0-beta.5-setup.exe, not OneLaunch-1.0.0-beta.4-setup.exe"
    );
}

#[test]
fn an_installer_the_manifest_does_not_describe_is_refused() {
    let unsigned = fixture("latest-unsigned.yml");
    let other_name = unsigned.replace(
        "  - url: OneLaunch-1.0.0-beta.4-setup.exe",
        "  - url: OneLaunch-1.0.0-beta.5-setup.exe",
    );
    let larger = ManifestFile {
        size: 51,
        ..fixture_file()
    };
    let other_hash = ManifestFile {
        sha512: STANDARD.encode([7_u8; 64]),
        ..fixture_file()
    };
    for (text, measured) in [
        (other_name.as_str(), fixture_file()),
        (unsigned.as_str(), larger),
        (unsigned.as_str(), other_hash),
    ] {
        assert_eq!(refusal(prepared(text, &measured)), MISMATCH);
    }
}

#[test]
fn what_the_app_would_refuse_is_refused_before_signing() {
    let unsigned = fixture("latest-unsigned.yml");
    let web = format!("{unsigned}packages:\n  x64: placeholder\n");
    assert_eq!(
        refusal(prepared(&web, &fixture_file())),
        "the app would refuse this latest.yml (unsupported): the release uses a web installer"
    );
    assert_eq!(
        refusal(prepare(unsigned, &fixture_file(), &[])),
        "the app would refuse this latest.yml (no-keys): this build trusts no release key"
    );
    assert!(
        refusal(prepared("version: [1\n", &fixture_file()))
            .starts_with("latest.yml does not read: ")
    );
}

#[test]
fn the_signed_text_is_the_unsigned_fixture_plus_two_lines() {
    let signed = fixture("latest.yml");
    let text = signed_text(
        &fixture("latest-unsigned.yml"),
        &field(&signed, "signature: "),
        &field(&signed, "keyId: "),
    );
    assert_eq!(text, signed);
    let keys: serde_json::Value = serde_json::from_str(&fixture("README-keys.json")).unwrap();
    let throwaway = ReleaseKey {
        id: keys["keyId"].as_str().unwrap(),
        spki: keys["throwawayPublicKeySpkiBase64"].as_str().unwrap(),
    };
    let verified = verify_text(&text, &[throwaway]).unwrap();
    assert_eq!(verified.file, fixture_file());
    assert_eq!(
        signed_text("version: 1.0.0", "S", "K"),
        "version: 1.0.0\nsignature: 'S'\nkeyId: 'K'\n"
    );
}

#[test]
fn the_signature_is_put_down_to_the_trusted_key_that_made_it() {
    let (a, b) = (TestKey::new(1), TestKey::new(2));
    let trusted = [a.release_key(), b.release_key()];
    let unsigned = fixture("latest-unsigned.yml");
    let payload = canonical_payload("1.0.0-beta.4", &fixture_file());
    for key in [&a, &b] {
        let (text, verified) =
            attribute(&unsigned, &key.sign(payload.as_bytes()), &trusted).unwrap();
        assert_eq!(verified.key_id, key.id);
        assert!(text.starts_with(&unsigned));
        assert!(text.ends_with(&format!("keyId: '{}'\n", key.id)));
    }
}

#[test]
fn a_signature_by_a_key_the_app_does_not_trust_is_refused() {
    let (a, b, c) = (TestKey::new(1), TestKey::new(2), TestKey::new(3));
    let trusted = [a.release_key(), b.release_key()];
    let unsigned = fixture("latest-unsigned.yml");
    let payload = canonical_payload("1.0.0-beta.4", &fixture_file());
    assert_eq!(
        refusal(attribute(&unsigned, &c.sign(payload.as_bytes()), &trusted)),
        "the signature was not made by a key this app trusts; nothing was written"
    );
    let mut short = a.sign(payload.as_bytes());
    short.pop();
    assert!(
        refusal(attribute(&unsigned, &short, &trusted)).starts_with("the signature is 63 bytes")
    );
}

#[test]
fn the_signed_copy_goes_beside_the_input_and_never_over_it() {
    let dir = scratch("output");
    assert_eq!(
        output_path(&dir.join("latest.yml")).unwrap(),
        dir.join("latest.signed.yml")
    );
    assert_eq!(
        output_path(Path::new("latest.yml")).unwrap(),
        Path::new(".").join("latest.signed.yml")
    );
    for name in ["latest.signed.yml", "LATEST.SIGNED.YML"] {
        assert!(refusal(output_path(&dir.join(name))).starts_with("the manifest to sign is named"));
    }

    let key = TestKey::new(1);
    let (installer, manifest) = release(&dir, "1.2.3");
    let before = fs::read(&manifest).unwrap();
    let signed = sign_manifest(
        &installer,
        &manifest,
        &sha512_of_file(&installer).unwrap(),
        &[key.release_key()],
        |payload| Ok(key.sign(payload)),
    )
    .unwrap();
    assert_eq!(signed.path, dir.join("latest.signed.yml"));
    assert_eq!(fs::read(&manifest).unwrap(), before);
    assert_eq!(
        fs::read_to_string(&signed.path).unwrap(),
        signed_text(
            &String::from_utf8(before).unwrap(),
            &STANDARD.encode(
                key.sign(canonical_payload("1.2.3", &measure(&installer).unwrap()).as_bytes())
            ),
            &key.id
        )
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_signed_copy_that_is_a_hard_link_to_the_input_leaves_the_input_unsigned() {
    let dir = scratch("hard-link");
    let key = TestKey::new(1);
    let (installer, manifest) = release(&dir, "1.2.3");
    let before = fs::read(&manifest).unwrap();
    fs::hard_link(&manifest, dir.join("latest.signed.yml")).unwrap();
    let signed = sign_manifest(
        &installer,
        &manifest,
        &sha512_of_file(&installer).unwrap(),
        &[key.release_key()],
        |payload| Ok(key.sign(payload)),
    )
    .unwrap();
    assert_eq!(fs::read(&manifest).unwrap(), before);
    assert_eq!(
        verify_text(
            &fs::read_to_string(&signed.path).unwrap(),
            &[key.release_key()]
        )
        .unwrap()
        .key_id,
        key.id
    );
    assert!(!dir.join("latest.signed.yml.partial").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_partial_copy_an_earlier_run_left_is_not_left_behind() {
    let dir = scratch("partial");
    let key = TestKey::new(1);
    let (installer, manifest) = release(&dir, "1.2.3");
    fs::write(
        dir.join("latest.signed.yml.partial"),
        b"left by an earlier run",
    )
    .unwrap();
    sign_manifest(
        &installer,
        &manifest,
        &sha512_of_file(&installer).unwrap(),
        &[key.release_key()],
        |payload| Ok(key.sign(payload)),
    )
    .unwrap();
    assert!(!dir.join("latest.signed.yml.partial").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_refused_signature_writes_nothing() {
    let dir = scratch("refused");
    let (trusted, stranger) = (TestKey::new(1), TestKey::new(3));
    let (installer, manifest) = release(&dir, "1.2.3");
    let result = sign_manifest(
        &installer,
        &manifest,
        &sha512_of_file(&installer).unwrap(),
        &[trusted.release_key()],
        |payload| Ok(stranger.sign(payload)),
    );
    assert!(refusal(result).starts_with("the signature was not made by a key this app trusts"));
    assert!(!dir.join("latest.signed.yml").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn verify_accepts_what_sign_wrote_and_refuses_one_changed_byte() {
    let dir = scratch("verify");
    let (other, key) = (TestKey::new(1), TestKey::new(2));
    let trusted = [other.release_key(), key.release_key()];
    let (installer, manifest) = release(&dir, "1.2.3");
    let signed = sign_manifest(
        &installer,
        &manifest,
        &sha512_of_file(&installer).unwrap(),
        &trusted,
        |payload| Ok(key.sign(payload)),
    )
    .unwrap();
    let verified = verify(&installer, &signed.path, &trusted).unwrap();
    assert_eq!(
        (verified.version.as_str(), verified.key_id.as_str()),
        ("1.2.3", key.id.as_str())
    );

    let original = fs::read(&installer).unwrap();
    let mut changed = original.clone();
    changed[0] ^= 1;
    fs::write(&installer, &changed).unwrap();
    assert_eq!(
        refusal(verify(&installer, &signed.path, &trusted)),
        "latest.yml does not describe this installer: its name, size or SHA-512 differ"
    );
    fs::write(&installer, &original).unwrap();

    let text = fs::read_to_string(&signed.path).unwrap();
    let signature = field(&text, "signature: ");
    let flipped = if signature.starts_with('A') { "B" } else { "A" };
    let edits = [
        text.replacen("version: 1.2.3\n", "version: 1.2.4\n", 1),
        text.replacen(&signature, &format!("{flipped}{}", &signature[1..]), 1),
    ];
    for edited in edits {
        assert_ne!(edited, text);
        let path = dir.join("edited.yml");
        fs::write(&path, edited).unwrap();
        assert_eq!(
            refusal(verify(&installer, &path, &trusted)),
            "latest.yml is refused (bad-signature): the release signature does not match"
        );
    }
    assert_eq!(
        refusal(verify(&installer, &manifest, &trusted)),
        "latest.yml is refused (unsigned): the release is not signed"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn openssl_below_3_does_not_count() {
    assert_eq!(openssl_major("OpenSSL 1.1.1p  21 Jun 2022\n"), Some(1));
    assert_eq!(
        openssl_major("OpenSSL 3.2.1 30 Jan 2024 (Library: OpenSSL 3.2.1 30 Jan 2024)"),
        Some(3)
    );
    assert_eq!(openssl_major("LibreSSL 3.8.2"), None);
    assert_eq!(openssl_major(""), None);
}

#[test]
fn a_missing_openssl_is_named_plainly() {
    let missing = scratch("no-openssl").join("openssl.exe");
    assert_eq!(refusal(openssl_3(&missing)), NO_OPENSSL);
    assert_eq!(
        refusal(openssl_sign(&missing, Path::new("unused"), b"payload")),
        NO_OPENSSL
    );
}

#[test]
fn options_take_both_spellings_and_refuse_the_rest() {
    let args =
        |list: &[&str]| -> Vec<String> { list.iter().map(|arg| (*arg).to_owned()).collect() };
    let found = options(
        &args(&["--installer", "a.exe", "--manifest=b.yml"]),
        &["--installer", "--manifest"],
        &["--openssl"],
        VERIFY_USAGE,
    )
    .unwrap();
    assert_eq!(found["--installer"], "a.exe");
    assert_eq!(found["--manifest"], "b.yml");
    assert!(!found.contains_key("--openssl"));
    for bad in [
        &["--installer", "a.exe"][..],
        &[
            "--installer",
            "a.exe",
            "--manifest",
            "b.yml",
            "--installer",
            "c.exe",
        ],
        &[
            "--installer",
            "a.exe",
            "--manifest",
            "b.yml",
            "--other",
            "x",
        ],
        &["--installer", "a.exe", "--manifest"],
        &["--installer=", "--manifest", "b.yml"],
    ] {
        let result = options(
            &args(bad),
            &["--installer", "--manifest"],
            &[],
            VERIFY_USAGE,
        );
        assert_eq!(refusal(result), VERIFY_USAGE);
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn an_installer_other_than_the_one_the_build_made_is_refused_before_signing() {
    let dir = scratch("not-built");
    let key = TestKey::new(1);
    let (installer, manifest) = release(&dir, "1.2.3");
    let built = sha512_of_file(&installer).unwrap();
    let other = STANDARD.encode([7_u8; 64]);
    let signed = std::cell::Cell::new(false);
    let result = sign_manifest(
        &installer,
        &manifest,
        &other,
        &[key.release_key()],
        |payload| {
            signed.set(true);
            Ok(key.sign(payload))
        },
    );
    assert_eq!(
        refusal(result),
        format!(
            "this is not the installer the build made: it hashes to SHA-512 {built}, and the build's log printed {other}; do not sign it"
        )
    );
    assert!(!signed.get());
    assert!(!dir.join("latest.signed.yml").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_build_line_carries_the_value_sign_manifest_takes() {
    let dir = scratch("built-line");
    let (installer, manifest) = release(&dir, "1.2.3");
    let file = measure(&installer).unwrap();
    let line = feed::built_line(&file.url, file.size, &file.sha512);
    assert_eq!(
        line,
        format!(
            "Built installer: {}, {} bytes, SHA-512 {} (give this SHA-512 to sign-manifest as --built-sha512)",
            file.url, file.size, file.sha512
        )
    );
    assert!(
        fs::read_to_string(&manifest)
            .unwrap()
            .contains(&file.sha512)
    );
    let key = TestKey::new(1);
    sign_manifest(
        &installer,
        &manifest,
        &file.sha512,
        &[key.release_key()],
        |payload| Ok(key.sign(payload)),
    )
    .unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sign_takes_every_argument_and_an_openssl_by_its_full_path_alone() {
    let dir = scratch("sign-options");
    let openssl = dir.join("openssl.exe");
    fs::write(&openssl, b"stand-in").unwrap();
    let openssl_arg = openssl.display().to_string();
    let all = [
        "--installer",
        "a.exe",
        "--manifest",
        "b.yml",
        "--key",
        "k.pem",
        "--openssl",
        openssl_arg.as_str(),
        "--built-sha512",
        "c2hh",
    ];
    let found = sign_options(&args(&all)).unwrap();
    assert_eq!(found.openssl, openssl);
    assert_eq!(found.built_sha512, "c2hh");
    assert_eq!(found.key, Path::new("k.pem"));
    for missing in ["--openssl", "--built-sha512", "--key"] {
        let at = all.iter().position(|arg| *arg == missing).unwrap();
        let without: Vec<&str> = all
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != at && *index != at + 1)
            .map(|(_, arg)| *arg)
            .collect();
        assert_eq!(refusal(sign_options(&args(&without))), SIGN_USAGE);
    }
    for bare in [
        "openssl",
        "openssl.exe",
        "bin\\openssl.exe",
        "\\bin\\openssl.exe",
    ] {
        let mut given = all;
        given[7] = bare;
        assert!(
            refusal(sign_options(&args(&given))).starts_with(&format!(
                "--openssl is {bare}: give the full path of openssl.exe"
            )),
            "{bare}"
        );
        assert!(refusal(openssl_3(Path::new(bare))).starts_with("--openssl is "));
    }
    let missing = dir.join("missing").join("openssl.exe");
    let missing_arg = missing.display().to_string();
    let mut given = all;
    given[7] = missing_arg.as_str();
    assert_eq!(refusal(sign_options(&args(&given))), NO_OPENSSL);
    given[7] = dir.to_str().unwrap();
    assert_eq!(refusal(sign_options(&args(&given))), NO_OPENSSL);
    assert!(SIGN_USAGE.contains("--openssl <full path of openssl.exe>"));
    assert!(SIGN_USAGE.contains("--built-sha512 <base64>"));
    assert!(!SIGN_USAGE.contains('['));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_held_payload_can_be_read_and_not_written_removed_or_renamed() {
    let dir = scratch("held");
    let path = dir.join("payload");
    fs::write(&path, b"the payload").unwrap();
    let held = held_payload(&path, b"the payload").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"the payload");
    assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
    assert!(fs::write(&path, b"another payload").is_err());
    assert!(fs::remove_file(&path).is_err());
    assert!(fs::rename(&path, dir.join("moved")).is_err());
    assert!(fs::rename(&dir, dir.with_extension("moved")).is_err());
    drop(held);
    fs::write(&path, b"another payload").unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_payload_swapped_before_the_hold_is_refused() {
    let dir = scratch("swapped");
    let path = dir.join("payload");
    for swapped in [
        &b"another payload"[..],
        b"the payload and more",
        b"the payloa",
        b"",
    ] {
        fs::write(&path, swapped).unwrap();
        assert_eq!(
            refusal(held_payload(&path, b"the payload")),
            PAYLOAD_SWAPPED
        );
    }
    fs::remove_file(&path).unwrap();
    assert!(refusal(held_payload(&path, b"the payload")).starts_with("could not hold "));
    fs::remove_dir_all(&dir).unwrap();
}

fn openssl_3_on_path() -> Option<PathBuf> {
    let path = spawn::env("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("openssl.exe"))
        .filter(|candidate| candidate.is_absolute())
        .find(|candidate| openssl_3(candidate).is_ok())
}

fn round_trip_may_be_skipped(github_actions: Option<&str>) -> bool {
    github_actions != Some("true")
}

#[test]
fn the_openssl_round_trip_is_skipped_on_a_pc_and_never_on_a_github_runner() {
    assert!(round_trip_may_be_skipped(None));
    assert!(round_trip_may_be_skipped(Some("")));
    assert!(round_trip_may_be_skipped(Some("false")));
    assert!(!round_trip_may_be_skipped(Some("true")));
}

#[test]
fn a_real_openssl_signs_what_the_app_accepts() {
    let Some(found) = openssl_3_on_path() else {
        assert!(
            round_trip_may_be_skipped(spawn::env("GITHUB_ACTIONS").as_deref()),
            "a GitHub runner must sign with OpenSSL 3 or newer, and none is on its PATH"
        );
        println!("no OpenSSL 3 or newer on PATH: the end-to-end signing test did not run");
        return;
    };
    println!("the end-to-end signing test runs {}", found.display());
    let openssl = found.as_path();
    let dir = scratch("openssl");
    let key = dir.join("test-signing.key");
    let public = dir.join("test-signing-public.der");
    spawn::checked(
        spawn::command(openssl)
            .args(["genpkey", "-algorithm", "ed25519", "-out"])
            .arg(&key),
        "openssl genpkey",
    )
    .unwrap();
    spawn::checked(
        spawn::command(openssl)
            .args(["pkey", "-in"])
            .arg(&key)
            .args(["-pubout", "-outform", "DER", "-out"])
            .arg(&public),
        "openssl pkey",
    )
    .unwrap();
    let der = fs::read(&public).unwrap();
    let (id, spki) = (key_id_of(&der), STANDARD.encode(&der));
    let other = TestKey::new(1);
    let trusted = [
        other.release_key(),
        ReleaseKey {
            id: &id,
            spki: &spki,
        },
    ];
    let (installer, manifest) = release(&dir, "1.2.3");
    let built = sha512_of_file(&installer).unwrap();
    let signed = sign_manifest(&installer, &manifest, &built, &trusted, |payload| {
        openssl_sign(openssl, &key, payload)
    })
    .unwrap();
    assert_eq!(
        verify(&installer, &signed.path, &trusted).unwrap().key_id,
        id
    );
    fs::remove_dir_all(&dir).unwrap();
}

fn workspace_tag() -> String {
    format!("v{}", crate::installer::app_version().unwrap())
}

#[test]
fn the_workspace_version_with_a_v_above_a_lower_published_tag_is_accepted() {
    tag_command(&args(&["--tag", &workspace_tag(), "--published", "v0.0.1"]))
        .expect("the tag the release workflow pushes for this workspace must pass");
    assert_eq!(
        verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0-beta.2").unwrap(),
        "1.0.0-beta.4 is above the published 1.0.0-beta.2"
    );
}

#[test]
fn a_tag_without_the_v_is_refused_because_release_tags_are_v_and_the_version() {
    let version = crate::installer::app_version().unwrap();
    let result = tag_command(&args(&["--tag", &version, "--published", "v0.0.1"]));
    assert_eq!(
        refusal(result),
        format!(
            "the tag is {version:?}, but this workspace builds {version}: push the tag v{version}"
        )
    );
}

#[test]
fn a_tag_of_another_version_is_refused_because_the_installer_carries_the_workspace_version() {
    let version = crate::installer::app_version().unwrap();
    let result = tag_command(&args(&["--tag", "v9.9.9", "--published", "v0.0.1"]));
    assert_eq!(
        refusal(result),
        format!(
            "the tag is \"v9.9.9\", but this workspace builds {version}: push the tag v{version}"
        )
    );
    assert!(
        verify_tag("1.0.0-beta.4", "v1.0.0-beta.5", "v1.0.0-beta.2").is_err(),
        "a tag one prerelease off is still another version"
    );
}

#[test]
fn a_tag_with_surrounding_spaces_is_refused_because_the_tag_goes_into_the_download_address_as_written()
 {
    for tag in [" v1.0.0-beta.4", "v1.0.0-beta.4 ", "\tv1.0.0-beta.4\n"] {
        assert_eq!(
            refusal(verify_tag("1.0.0-beta.4", tag, "v1.0.0-beta.2")),
            format!(
                "the tag is {tag:?}, but this workspace builds 1.0.0-beta.4: push the tag v1.0.0-beta.4"
            )
        );
    }
}

#[test]
fn a_published_version_equal_to_the_candidate_is_refused_because_copies_on_it_would_not_update() {
    assert_eq!(
        refusal(verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0-beta.4")),
        "1.0.0-beta.4 is not above the published 1.0.0-beta.4: installed copies on 1.0.0-beta.4 would not take it as an update"
    );
}

#[test]
fn a_published_version_above_the_candidate_is_refused_because_copies_never_go_down() {
    assert_eq!(
        refusal(verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0")),
        "1.0.0-beta.4 is not above the published 1.0.0: installed copies on 1.0.0 would not take it as an update"
    );
    assert!(verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0-beta.5").is_err());
}

#[test]
fn prerelease_numbers_compare_as_numbers_not_as_text() {
    assert!(
        verify_tag("1.0.0-beta.10", "v1.0.0-beta.10", "v1.0.0-beta.9").is_ok(),
        "beta.10 is above beta.9, though \"10\" sorts before \"9\" as text"
    );
    assert!(
        verify_tag("1.0.0-beta.9", "v1.0.0-beta.9", "v1.0.0-beta.10").is_err(),
        "beta.9 is below beta.10"
    );
}

#[test]
fn a_release_is_above_its_own_prereleases() {
    assert!(
        verify_tag("1.0.0", "v1.0.0", "v1.0.0-beta.4").is_ok(),
        "1.0.0 is above 1.0.0-beta.4"
    );
    assert!(
        verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0").is_err(),
        "1.0.0-beta.4 is below 1.0.0"
    );
}

#[test]
fn a_published_tag_reads_the_same_with_or_without_its_v_as_the_app_reads_a_version() {
    for published in ["v1.0.0-beta.2", "1.0.0-beta.2", " v1.0.0-beta.2 "] {
        assert_eq!(
            verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", published).unwrap(),
            "1.0.0-beta.4 is above the published 1.0.0-beta.2",
            "{published:?}"
        );
    }
    for published in ["v1.0.0-beta.4", "1.0.0-beta.4"] {
        assert!(
            verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", published).is_err(),
            "{published:?}"
        );
    }
}

#[test]
fn a_published_tag_that_is_not_a_version_is_refused_because_the_rule_cannot_be_held_against_it() {
    for published in ["latest", "", "v", "vv1.0.0", "1.0", "v1.0.0-beta.02"] {
        assert_eq!(
            refusal(verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", published)),
            format!(
                "the published release's tag {published:?} is not a version the app's updater reads, so 1.0.0-beta.4 cannot be held against it"
            )
        );
    }
}

#[test]
fn build_metadata_is_left_out_of_the_comparison_as_the_app_leaves_it_out() {
    assert!(
        verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0-beta.4+build.7").is_err(),
        "the app takes 1.0.0-beta.4 and 1.0.0-beta.4+build.7 as the same version, so it is no update"
    );
    assert!(
        verify_tag(
            "1.0.0-beta.4+build.1",
            "v1.0.0-beta.4+build.1",
            "v1.0.0-beta.4+build.0"
        )
        .is_err(),
        "build metadata alone never makes a version newer"
    );
    assert_eq!(
        verify_tag("1.0.0-beta.4", "v1.0.0-beta.4", "v1.0.0-beta.3+build.9").unwrap(),
        "1.0.0-beta.4 is above the published 1.0.0-beta.3+build.9"
    );
}

#[test]
fn the_tag_command_takes_both_arguments_and_nothing_else() {
    for bad in [
        &["--tag", "v1.0.0"][..],
        &["--published", "v1.0.0"],
        &["--tag", "v1.0.0", "--published", "v0.1.0", "--other", "x"],
        &["--tag=", "--published", "v0.1.0"],
    ] {
        assert_eq!(refusal(tag_command(&args(bad))), TAG_USAGE);
    }
}
