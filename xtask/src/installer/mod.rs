pub mod feed;
mod fetch;
mod lang;
mod makensis;
mod script;
mod stage;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha512};

use crate::{notices, spawn, workspace};
use script::{Build, HeaderPaths, Pass};

const ONLY_ON_RUNNERS: &str = "The installer is built and run on GitHub's runners only: this command needs GITHUB_ACTIONS=true and RUNNER_ENVIRONMENT=github-hosted, and does nothing here.";
const NOT_INSTALLED: &str = "An installer must hold an installed build: the workflow sets ONELAUNCH_INSTALLED_BUILD=1 on this step, and it is not set to 1.";
const USAGE: &str = "usage: cargo xtask installer";
const WRITER_LIMIT: Duration = Duration::from_secs(120);

pub fn refusal(lookup: &dyn Fn(&str) -> Option<String>) -> Option<&'static str> {
    let hosted = lookup("GITHUB_ACTIONS").as_deref() == Some("true")
        && lookup("RUNNER_ENVIRONMENT").as_deref() == Some("github-hosted");
    if !hosted {
        return Some(ONLY_ON_RUNNERS);
    }
    if lookup("ONELAUNCH_INSTALLED_BUILD").as_deref() != Some("1") {
        return Some(NOT_INSTALLED);
    }
    None
}

struct Layout {
    root: PathBuf,
    target: PathBuf,
    tools: PathBuf,
    app: PathBuf,
    nsis: PathBuf,
    work: PathBuf,
    out: PathBuf,
}

impl Layout {
    fn new(target: &Path) -> Self {
        let base = target.join("installer");
        Self {
            root: workspace::root().to_path_buf(),
            target: target.to_path_buf(),
            tools: base.join("tools"),
            app: base.join("app"),
            nsis: base.join("nsis"),
            work: base.join("work"),
            out: base.join("out"),
        }
    }
}

fn step(name: &str) {
    println!("== installer: {name}");
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

fn env_path(name: &str) -> Result<PathBuf> {
    spawn::env(name)
        .map(PathBuf::from)
        .with_context(|| format!("{name} is not set"))
}

pub fn run(args: &[String]) -> Result<()> {
    if let Some(refusal) = refusal(&spawn::env) {
        bail!(refusal);
    }
    if !args.is_empty() {
        bail!(USAGE);
    }
    let system_root = env_path("SystemRoot")?;
    let seven_zip = env_path("ProgramFiles")?.join("7-Zip").join("7z.exe");
    let metadata = notices::metadata()?;
    let layout = Layout::new(Path::new(&metadata.target_directory));
    let version = app_version()?;

    step("check the templates and the include");
    let templates = stage::tree(&layout.root.join(stage::TEMPLATES))?;
    let problems = stage::tree_differences(
        &templates,
        &stage::tree(&layout.root.join(stage::ORACLE_TEMPLATES))?,
    );
    let include_problems = stage::include_problems(
        &fs::read(layout.root.join(stage::INCLUDE))?,
        &fs::read(layout.root.join(stage::ORACLE_INCLUDE))?,
    );
    if !problems.is_empty() || !include_problems.is_empty() {
        bail!("{}", [problems, include_problems].concat().join("\n"));
    }

    step("fetch the tools");
    let fetched = fetch::fetch_all(&layout.tools, &system_root, &seven_zip)?;

    step("build OneLaunch.exe");
    workspace::run("cargo", &["build", "--locked", "--release", "-p", "ol-app"])?;
    let exe = layout.target.join("release").join("OneLaunch.exe");

    step("write the notices");
    let copying = fs::read(fetched.nsis.join("COPYING"))
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    if copying.is_none() {
        println!(
            "   the NSIS bundle has no COPYING at its root; the notices name its licence without the text"
        );
    }
    let notices = notices::generate(&metadata, copying.as_deref())?;

    step("stage and pack the app");
    stage::fresh_dir(&layout.app)?;
    fs::copy(&exe, layout.app.join("OneLaunch.exe")).context("could not copy OneLaunch.exe")?;
    fs::write(layout.app.join(notices::FILE), &notices)?;
    let unpacked_bytes = stage::unpacked_bytes(&layout.app)?;
    stage::fresh_dir(&layout.out)?;
    let mut build = Build {
        version: version.clone(),
        project: text(&layout.root),
        dist: text(&layout.out),
        icon: text(
            &layout
                .root
                .join("oracle")
                .join("assets")
                .join("icons")
                .join("app.ico"),
        ),
        archive_sha512_hex: String::new(),
        unpacked_bytes,
    };
    let archive = PathBuf::from(build.archive_path());
    let mut pack = spawn::command(&seven_zip);
    pack.args(stage::pack_args(&text(&archive)))
        .current_dir(&layout.app);
    spawn::checked(&mut pack, "7z for the app archive")?;
    let archive_bytes = fs::read(&archive)?;
    build.archive_sha512_hex = stage::upper_hex(&Sha512::digest(&archive_bytes));

    step("stage the templates");
    stage::fresh_dir(&layout.nsis)?;
    stage::copy_tree(&templates, &layout.nsis)?;
    fs::write(
        layout.nsis.join("include").join("StdUtils.nsh"),
        &fetched.std_utils,
    )?;

    step("generate the script");
    stage::fresh_dir(&layout.work)?;
    let messages = layout.work.join("messages.nsh");
    let assisted = layout.work.join("assistedMessages.nsh");
    for (yaml, to) in [
        ("messages.yml", &messages),
        ("assistedMessages.yml", &assisted),
    ] {
        let messages = lang::read(&fs::read_to_string(layout.nsis.join(yaml))?)
            .with_context(|| format!("{yaml} is not in the shape this reader knows"))?;
        fs::write(to, lang::lang_strings(&messages)?)?;
    }
    let licence = layout.work.join("license.txt");
    fs::write(&licence, stage::licence_page(&workspace::read("LICENSE")?)?)?;
    let header = script::header(&HeaderPaths {
        templates: text(&layout.nsis),
        plugins: text(&fetched.resources.join("plugins")),
        messages: text(&messages),
        assisted_messages: text(&assisted),
        include_dir: text(&layout.root.join("installer")),
    });
    let installer_nsi = fs::read_to_string(layout.nsis.join("installer.nsi"))?;
    let makensis = fetched.nsis.join("Bin").join("makensis.exe");
    let commands = script::commands(&build)?;

    step("pass 1: the uninstaller");
    makensis::compile(
        &makensis,
        &fetched.nsis,
        &layout.nsis,
        &script::makensis_args(&script::defines(&build, Pass::Uninstaller), &commands),
        &script::script(&header, &installer_nsi, None),
    )?;
    let installer = PathBuf::from(build.installer_path());
    let uninstaller = PathBuf::from(build.uninstaller_path());
    makensis::write_uninstaller(&installer, &uninstaller, WRITER_LIMIT)?;

    step("pass 2: the installer");
    makensis::compile(
        &makensis,
        &fetched.nsis,
        &layout.nsis,
        &script::makensis_args(&script::defines(&build, Pass::Installer), &commands),
        &script::script(&header, &installer_nsi, Some(&text(&licence))),
    )?;
    let setup = fs::read(&installer).context("pass 2 wrote no installer")?;
    if setup.len() < archive_bytes.len() {
        bail!(
            "the installer ({} bytes) is smaller than the archive it embeds ({} bytes)",
            setup.len(),
            archive_bytes.len()
        );
    }
    fs::remove_file(&uninstaller)?;
    fs::remove_file(&archive)?;

    step("write latest.yml");
    let sha512 = fetch::sri("sha512", &setup)?;
    let sha512 = sha512.trim_start_matches("sha512-");
    let date = feed::release_date(time::OffsetDateTime::now_utc())?;
    let yml = feed::latest_yml(
        &version,
        &build.installer_name(),
        sha512,
        setup.len() as u64,
        &date,
    );
    fs::write(layout.out.join("latest.yml"), &yml)?;

    println!("== installer: done, in target\\installer\\out");
    println!("   {} ({} bytes)", build.installer_name(), setup.len());
    println!("   latest.yml ({} bytes)", yml.len());
    println!(
        "   app: OneLaunch.exe and {} ({unpacked_bytes} bytes unpacked, {} bytes packed)",
        notices::FILE,
        archive_bytes.len()
    );
    println!(
        "{}",
        feed::built_line(&build.installer_name(), setup.len() as u64, sha512)
    );
    Ok(())
}

pub fn app_version() -> Result<String> {
    let json = workspace::output(
        "cargo",
        &[
            "metadata",
            "--locked",
            "--offline",
            "--format-version",
            "1",
            "--no-deps",
        ],
    )?;
    let metadata: serde_json::Value = serde_json::from_slice(&json)?;
    metadata["packages"]
        .as_array()
        .and_then(|packages| packages.iter().find(|package| package["name"] == "ol-app"))
        .and_then(|package| package["version"].as_str())
        .map(str::to_owned)
        .context("cargo metadata names no version for ol-app")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn it_refuses_anywhere_but_a_github_hosted_runner() {
        for pairs in [
            &[][..],
            &[("GITHUB_ACTIONS", "true")][..],
            &[("RUNNER_ENVIRONMENT", "github-hosted")][..],
            &[
                ("GITHUB_ACTIONS", "true"),
                ("RUNNER_ENVIRONMENT", "self-hosted"),
                ("ONELAUNCH_INSTALLED_BUILD", "1"),
            ][..],
            &[
                ("GITHUB_ACTIONS", "TRUE"),
                ("RUNNER_ENVIRONMENT", "github-hosted"),
                ("ONELAUNCH_INSTALLED_BUILD", "1"),
            ][..],
            &[
                ("GITHUB_ACTIONS", "true "),
                ("RUNNER_ENVIRONMENT", "github-hosted"),
                ("ONELAUNCH_INSTALLED_BUILD", "1"),
            ][..],
        ] {
            assert_eq!(refusal(&lookup(pairs)), Some(ONLY_ON_RUNNERS), "{pairs:?}");
        }
        assert!(ONLY_ON_RUNNERS.contains("GitHub's runners only"));
    }

    #[test]
    fn on_a_runner_it_needs_the_installed_build() {
        let base = [
            ("GITHUB_ACTIONS", "true"),
            ("RUNNER_ENVIRONMENT", "github-hosted"),
        ];
        assert_eq!(refusal(&lookup(&base)), Some(NOT_INSTALLED));
        assert_eq!(
            refusal(&lookup(&[
                base[0],
                base[1],
                ("ONELAUNCH_INSTALLED_BUILD", "true")
            ])),
            Some(NOT_INSTALLED)
        );
        assert_eq!(
            refusal(&lookup(&[
                base[0],
                base[1],
                ("ONELAUNCH_INSTALLED_BUILD", "1")
            ])),
            None
        );
    }
}
