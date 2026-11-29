use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use ol_services::updates::manifest::ReleaseKey;
use ol_services::updates::release_keys::RELEASE_KEYS;
use ol_services::whats_new::{RELEASES, Release};
use regex::Regex;
use serde::Deserialize;

use super::{
    is_newer, openssl_program, openssl_sign, options, read_version, sign_manifest, verify,
    verify_tag,
};
use crate::{installer, spawn, workspace};

pub const USAGE: &str = "usage: cargo run --locked -p xtask --features release -- release [--key <primary key file>] [--openssl <full path of openssl.exe>] [--gh <full path of gh.exe>] [--notes <file>]; a path left out is read from ONELAUNCH_RELEASE_KEY, ONELAUNCH_RELEASE_OPENSSL or ONELAUNCH_RELEASE_GH";

// Where installed copies look for a release, and where the release workflow runs; a test holds it to the app's feed.
pub const REPOSITORY: &str = "rjf2016/one-launch";
const WORKFLOW: &str = "release.yml";
const MANIFEST_NAME: &str = "latest.yml";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub database_id: u64,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub head_sha: String,
    pub head_branch: Option<String>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub tag_name: String,
    pub is_draft: bool,
    pub is_prerelease: bool,
    pub is_latest: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    pub size: u64,
    pub sha512: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Ready<'a> {
    pub version: &'a str,
    pub file: &'a str,
    pub size: u64,
    pub sha512: &'a str,
    pub key_id: &'a str,
    pub run: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Published,
    LeftAsDraft,
}

pub trait Hub {
    fn runs(&self) -> Result<Vec<Run>>;
    fn log(&self, run: u64) -> Result<String>;
    fn download_run(&self, run: u64, name: &str, dir: &Path) -> Result<()>;
    fn releases(&self) -> Result<Vec<Listed>>;
    fn create_draft(&self, tag: &str, title: &str, notes: &Path, files: [&Path; 2]) -> Result<()>;
    fn assets(&self, tag: &str) -> Result<Vec<String>>;
    fn download_release(&self, tag: &str, names: [&str; 2], dir: &Path) -> Result<()>;
    fn publish(&self, tag: &str) -> Result<()>;
}

pub struct Plan<'a> {
    pub version: &'a str,
    pub commit: &'a str,
    pub notes: &'a str,
    // A new, empty folder.
    pub work: &'a Path,
    pub keys: &'a [ReleaseKey<'a>],
}

pub fn pick_run(runs: Vec<Run>, tag: &str, commit: &str) -> Result<Run> {
    let run = runs
        .into_iter()
        .filter(|run| run.head_branch.as_deref() == Some(tag))
        .max_by_key(|run| run.database_id)
        .with_context(|| {
            format!("the release workflow has no run for {tag}: push the tag and wait for its run")
        })?;
    if run.status.as_deref() != Some("completed") {
        bail!(
            "the release run for {tag} has not finished: {}; come back when it is green",
            run.url
        );
    }
    if run.conclusion.as_deref() != Some("success") {
        bail!(
            "the newest release run for {tag} did not pass: {}; it attached nothing, so delete the tag, fix main and tag again",
            run.url
        );
    }
    if run.head_sha != commit {
        bail!(
            "the release run for {tag} built commit {}, but the tag in this checkout is on {commit}; nothing was downloaded",
            run.head_sha
        );
    }
    Ok(run)
}

// The one line the build prints last, wherever the log's own prefix puts it. More than one such line means the log is not what one build wrote.
pub fn built_in_log(log: &str, version: &str) -> Result<Built> {
    let name = regex::escape(&installer_name(version));
    let line = Regex::new(&format!(
        r"Built installer: {name}, ([0-9]+) bytes, SHA-512 ([A-Za-z0-9+/]{{86}}==)(?:\s|$)"
    ))?;
    let mut found = line.captures_iter(log);
    let (Some(only), None) = (found.next(), found.next()) else {
        bail!(
            "the run's log does not hold exactly one `Built installer: {}` line; nothing was downloaded",
            installer_name(version)
        );
    };
    Ok(Built {
        size: only[1].parse()?,
        sha512: only[2].to_owned(),
    })
}

pub fn installer_name(version: &str) -> String {
    format!("OneLaunch-{version}-setup.exe")
}

pub fn notes_for(version: &str) -> Result<String> {
    RELEASES
        .iter()
        .find(|release| release.version == version)
        .map(notes_of)
        .with_context(|| {
            format!(
                "What's New has no entry for {version}: a release goes out with its notes; add the entry, or give other notes with --notes <file>"
            )
        })
}

pub fn notes_of(release: &Release) -> String {
    let mut text = String::new();
    if let Some(intro) = release.intro {
        text.push_str(intro);
        text.push_str("\n\n");
    }
    for section in release.sections {
        text.push_str(&format!("## {}\n\n", section.heading));
        for item in section.items {
            text.push_str(&format!("- **{}**", item.lead));
            if let Some(detail) = item.detail {
                text.push(' ');
                text.push_str(detail);
            }
            text.push('\n');
        }
        text.push('\n');
    }
    format!("{}\n", text.trim_end())
}

enum Standing {
    Absent,
    Draft,
}

fn standing(releases: &[Listed], version: &str, tag: &str) -> Result<Standing> {
    let latest = releases
        .iter()
        .find(|release| release.is_latest && !release.is_draft)
        .with_context(|| {
            format!(
                "{REPOSITORY} has no published release that GitHub names the latest, so {version} cannot be held above it"
            )
        })?;
    let mut same = releases.iter().filter(|release| release.tag_name == tag);
    match (same.next(), same.next()) {
        (_, Some(_)) => bail!(
            "{REPOSITORY} holds more than one release for {tag}: remove the stray one on GitHub first"
        ),
        (Some(release), None) if !release.is_draft => bail!(
            "{version} is already published in {REPOSITORY}; a published release is never signed or uploaded again, a fix is a new version"
        ),
        (found, None) => {
            verify_tag(version, tag, &latest.tag_name)?;
            if let Some(higher) = higher_full_release(releases, version, tag) {
                bail!(
                    "{version} is not above {higher}, a full release of {REPOSITORY} that GitHub does not name the latest; nothing was published"
                );
            }
            Ok(if found.is_some() {
                Standing::Draft
            } else {
                Standing::Absent
            })
        }
    }
}

fn higher_full_release<'a>(releases: &'a [Listed], version: &str, tag: &str) -> Option<&'a str> {
    let ours = read_version(version)?;
    releases
        .iter()
        .filter(|release| !release.is_draft && !release.is_prerelease && release.tag_name != tag)
        .find(|release| {
            read_version(&release.tag_name).is_some_and(|theirs| is_newer(&theirs, &ours))
        })
        .map(|release| release.tag_name.as_str())
}

fn only_these(dir: &Path, names: [&str; 2]) -> Result<()> {
    let mut held: Vec<String> = fs::read_dir(dir)
        .with_context(|| format!("could not read {}", dir.display()))?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_>>()?;
    held.sort();
    let mut expected = names.map(str::to_owned).to_vec();
    expected.sort();
    if held != expected {
        bail!("{} holds {held:?}, not exactly {expected:?}", dir.display());
    }
    Ok(())
}

fn checked_copy(
    hub: &dyn Hub,
    tag: &str,
    version: &str,
    built: &Built,
    dir: &Path,
    keys: &[ReleaseKey<'_>],
) -> Result<String> {
    let name = installer_name(version);
    let names = [name.as_str(), MANIFEST_NAME];
    let mut assets = hub.assets(tag)?;
    assets.sort();
    let mut expected = names.map(str::to_owned).to_vec();
    expected.sort();
    if assets != expected {
        bail!("the release {tag} holds the files {assets:?}, not exactly {expected:?}");
    }
    hub.download_release(tag, names, dir)?;
    only_these(dir, names)?;
    let verified = verify(&dir.join(&name), &dir.join(MANIFEST_NAME), keys)?;
    if verified.file.sha512 != built.sha512 || verified.file.size != built.size {
        bail!(
            "the release {tag} holds an installer that is not the one the run built: it hashes to SHA-512 {}, and the run's log printed {}",
            verified.file.sha512,
            built.sha512
        );
    }
    Ok(verified.key_id)
}

pub fn release(
    plan: &Plan<'_>,
    hub: &dyn Hub,
    sign: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
    confirm: impl FnOnce(&Ready<'_>) -> Result<bool>,
) -> Result<Outcome> {
    let version = plan.version;
    let tag = format!("v{version}");
    let name = installer_name(version);
    let run = pick_run(hub.runs()?, &tag, plan.commit)?;
    let built = built_in_log(&hub.log(run.database_id)?, version)?;
    println!("Run      {}", run.url);
    println!("         its log says {name}, {} bytes", built.size);
    println!("         SHA-512 {}", built.sha512);
    match standing(&hub.releases()?, version, &tag)? {
        Standing::Draft => {
            println!("A draft of {tag} is there already: nothing is signed, the draft is checked.");
        }
        Standing::Absent => {
            let from_run = plan.work.join("built");
            hub.download_run(run.database_id, &format!("OneLaunch-{tag}"), &from_run)?;
            only_these(&from_run, [name.as_str(), MANIFEST_NAME])?;
            let installer = from_run.join(&name);
            println!("Installer {}", installer.display());
            let signed = sign_manifest(
                &installer,
                &from_run.join(MANIFEST_NAME),
                &built.sha512,
                plan.keys,
                sign,
            )?;
            let upload = plan.work.join("signed");
            fs::create_dir(&upload)?;
            let manifest = upload.join(MANIFEST_NAME);
            fs::rename(&signed.path, &manifest)?;
            let notes = plan.work.join("notes.md");
            fs::write(&notes, plan.notes)?;
            hub.create_draft(
                &tag,
                &format!("One Launch {version}"),
                &notes,
                [&installer, &manifest],
            )?;
        }
    }
    let key_id = checked_copy(
        hub,
        &tag,
        version,
        &built,
        &plan.work.join("draft"),
        plan.keys,
    )?;
    let ready = Ready {
        version,
        file: &name,
        size: built.size,
        sha512: &built.sha512,
        key_id: &key_id,
        run: &run.url,
    };
    if !confirm(&ready)? {
        return Ok(Outcome::LeftAsDraft);
    }
    // The answer can take minutes, and GitHub publishes whatever the draft holds by then: the draft is held to the same checks once more, as close to the publishing as it gets.
    if !matches!(standing(&hub.releases()?, version, &tag)?, Standing::Draft) {
        bail!("the draft of {tag} is gone from {REPOSITORY}; nothing was published");
    }
    checked_copy(
        hub,
        &tag,
        version,
        &built,
        &plan.work.join("draft-again"),
        plan.keys,
    )?;
    hub.publish(&tag)?;
    let listed = hub.releases()?;
    let published = listed.iter().any(|release| {
        release.tag_name == tag && !release.is_draft && !release.is_prerelease && release.is_latest
    });
    if !published {
        bail!(
            "{tag} was sent to be published, but GitHub does not list it as the latest full release of {REPOSITORY}: installed copies will not find it; look at the releases page now"
        );
    }
    if let Some(higher) = higher_full_release(&listed, version, &tag) {
        bail!(
            "{tag} is PUBLISHED and named the latest, but {REPOSITORY} also holds the higher release {higher}: name that one the latest on GitHub now"
        );
    }
    checked_copy(
        hub,
        &tag,
        version,
        &built,
        &plan.work.join("published"),
        plan.keys,
    )
    .with_context(|| {
        format!(
            "{tag} is PUBLISHED and does not check out: take it down on GitHub now, then find out what changed it"
        )
    })?;
    Ok(Outcome::Published)
}

struct Gh {
    program: PathBuf,
}

impl Gh {
    fn read(&self, args: &[&str]) -> Result<Vec<u8>> {
        let what = format!("gh {}", args[..2.min(args.len())].join(" "));
        Ok(spawn::checked(spawn::command(&self.program).args(args), &what)?.stdout)
    }

    fn act(&self, args: &[&str], paths: &[&Path]) -> Result<()> {
        let what = format!("gh {}", args[..2.min(args.len())].join(" "));
        let status = spawn::command(&self.program)
            .args(args)
            .args(paths)
            .status()
            .with_context(|| format!("could not start {what}"))?;
        if !status.success() {
            bail!("{what} failed ({status})");
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Assets {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
}

impl Hub for Gh {
    fn runs(&self) -> Result<Vec<Run>> {
        let json = self.read(&[
            "run",
            "list",
            "--repo",
            REPOSITORY,
            "--workflow",
            WORKFLOW,
            "--event",
            "push",
            "--limit",
            "50",
            "--json",
            "databaseId,status,conclusion,headSha,headBranch,url",
        ])?;
        serde_json::from_slice(&json).context("gh run list printed something unexpected")
    }

    fn log(&self, run: u64) -> Result<String> {
        let log = self.read(&[
            "run",
            "view",
            &run.to_string(),
            "--repo",
            REPOSITORY,
            "--log",
        ])?;
        Ok(String::from_utf8_lossy(&log).into_owned())
    }

    fn download_run(&self, run: u64, name: &str, dir: &Path) -> Result<()> {
        self.act(
            &[
                "run",
                "download",
                &run.to_string(),
                "--repo",
                REPOSITORY,
                "--name",
                name,
                "--dir",
            ],
            &[dir],
        )
    }

    fn releases(&self) -> Result<Vec<Listed>> {
        let json = self.read(&[
            "release",
            "list",
            "--repo",
            REPOSITORY,
            "--limit",
            "200",
            "--json",
            "tagName,isDraft,isPrerelease,isLatest",
        ])?;
        serde_json::from_slice(&json).context("gh release list printed something unexpected")
    }

    fn create_draft(&self, tag: &str, title: &str, notes: &Path, files: [&Path; 2]) -> Result<()> {
        let notes = notes
            .to_str()
            .context("the notes file's path is not plain text")?;
        self.act(
            &[
                "release",
                "create",
                tag,
                "--repo",
                REPOSITORY,
                "--draft",
                "--verify-tag",
                "--title",
                title,
                "--notes-file",
                notes,
            ],
            &files,
        )
    }

    fn assets(&self, tag: &str) -> Result<Vec<String>> {
        let json = self.read(&[
            "release", "view", tag, "--repo", REPOSITORY, "--json", "assets",
        ])?;
        let assets: Assets = serde_json::from_slice(&json)
            .context("gh release view printed something unexpected")?;
        Ok(assets.assets.into_iter().map(|asset| asset.name).collect())
    }

    fn download_release(&self, tag: &str, names: [&str; 2], dir: &Path) -> Result<()> {
        self.act(
            &[
                "release",
                "download",
                tag,
                "--repo",
                REPOSITORY,
                "--pattern",
                names[0],
                "--pattern",
                names[1],
                "--dir",
            ],
            &[dir],
        )
    }

    fn publish(&self, tag: &str) -> Result<()> {
        self.act(
            &[
                "release",
                "edit",
                tag,
                "--repo",
                REPOSITORY,
                "--draft=false",
                "--prerelease=false",
                "--latest",
            ],
            &[],
        )
    }
}

fn gh_program(gh: &Path) -> Result<()> {
    if !gh.is_absolute() || !gh.is_file() {
        bail!(
            "--gh is {}: give the full path of gh.exe, like C:\\Program Files\\GitHub CLI\\gh.exe; a bare name or a relative path could start another program, and this one publishes as you",
            gh.display()
        );
    }
    Ok(())
}

fn path_of(
    given: Option<&String>,
    variable: &str,
    flag: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf> {
    given
        .cloned()
        .or_else(|| env(variable).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .with_context(|| format!("no {flag} and no {variable}\n{USAGE}"))
}

#[derive(Debug)]
pub struct Paths {
    pub key: PathBuf,
    pub openssl: PathBuf,
    pub gh: PathBuf,
    pub notes: Option<PathBuf>,
}

pub fn paths(args: &[String], env: &dyn Fn(&str) -> Option<String>) -> Result<Paths> {
    let given = options(args, &[], &["--key", "--openssl", "--gh", "--notes"], USAGE)?;
    let paths = Paths {
        key: path_of(given.get("--key"), "ONELAUNCH_RELEASE_KEY", "--key", env)?,
        openssl: path_of(
            given.get("--openssl"),
            "ONELAUNCH_RELEASE_OPENSSL",
            "--openssl",
            env,
        )?,
        gh: path_of(given.get("--gh"), "ONELAUNCH_RELEASE_GH", "--gh", env)?,
        notes: given.get("--notes").map(PathBuf::from),
    };
    openssl_program(&paths.openssl)?;
    gh_program(&paths.gh)?;
    if !paths.key.is_file() {
        bail!("there is no key file at {}", paths.key.display());
    }
    Ok(paths)
}

fn git(args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(workspace::output("git", args)?)?
        .trim()
        .to_owned())
}

fn ask(ready: &Ready<'_>) -> Result<bool> {
    println!();
    println!("Checked: the draft in {REPOSITORY}, downloaded again.");
    println!("  Version  {}", ready.version);
    println!("  File     {}, {} bytes", ready.file, ready.size);
    println!("  SHA-512  {}", ready.sha512);
    println!("  Signed   by key {}", ready.key_id);
    println!("  Built by {}", ready.run);
    println!("Publishing offers this version to every installed copy.");
    print!(
        "Type {} to publish; anything else leaves the draft: ",
        ready.version
    );
    std::io::stdout().flush()?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    Ok(answer.trim() == ready.version)
}

pub fn command(args: &[String]) -> Result<()> {
    let paths = paths(args, &spawn::env)?;
    let version = installer::app_version()?;
    let tag = format!("v{version}");
    let commit = git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("refs/tags/{tag}^{{commit}}"),
    ])
    .with_context(|| {
        format!(
            "this checkout has no tag {tag}: the tag is the owner's to make and push, and it starts the build"
        )
    })?;
    if git(&["rev-parse", "HEAD"])? != commit {
        bail!(
            "this checkout is not on {tag}: check out the tagged commit, so that the notes, the keys and the checks are the release's own"
        );
    }
    let notes = match &paths.notes {
        Some(file) => fs::read_to_string(file)
            .with_context(|| format!("could not read {}", file.display()))?,
        None => notes_for(&version)?,
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let folder = workspace::root()
        .join("target")
        .join("releases")
        .join(&version);
    fs::create_dir_all(&folder)?;
    let work = folder.join(stamp.to_string());
    fs::create_dir(&work).with_context(|| format!("could not make {}", work.display()))?;
    println!("Release  {version} to {REPOSITORY}");
    println!("gh       {}", paths.gh.display());
    println!("Files    {}", work.display());
    let plan = Plan {
        version: &version,
        commit: &commit,
        notes: &notes,
        work: &work,
        keys: RELEASE_KEYS,
    };
    let hub = Gh { program: paths.gh };
    let outcome = release(
        &plan,
        &hub,
        |payload| openssl_sign(&paths.openssl, &paths.key, payload),
        ask,
    )?;
    match outcome {
        Outcome::Published => println!(
            "Published: {version} is the latest release of {REPOSITORY}, and it checks out as downloaded."
        ),
        Outcome::LeftAsDraft => println!(
            "Not published: the draft of {tag} stays in {REPOSITORY}. Run this again to publish it, or delete the draft on GitHub."
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
