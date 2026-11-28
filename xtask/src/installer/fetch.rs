use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha512};

use super::stage;
use crate::{spawn, workspace};

pub const TOOLS: &str = "installer/tools.json";
const PLUGINS: &str = "oracle/takeover/nsis/plugins.json";
const HELD_BACK: &str = "oracle/takeover/nsis/templates-held-back.json";
const USER_AGENT: &str = "one-launch-rs-installer-build";

#[derive(Deserialize)]
pub struct Tools {
    pub tools: Vec<Tool>,
}

#[derive(Deserialize)]
pub struct Tool {
    pub name: String,
    pub file: String,
    pub url: String,
    pub digest: String,
    pub unpack: String,
    pub member: Option<String>,
}

#[derive(Deserialize)]
struct Plugins {
    bundles: Vec<Bundle>,
    plugins: Vec<Plugin>,
}

#[derive(Deserialize)]
struct Bundle {
    name: String,
    #[serde(rename = "archiveDigest")]
    archive_digest: String,
}

#[derive(Deserialize)]
struct Plugin {
    bundle: String,
    location: String,
    digest: String,
}

#[derive(Deserialize)]
struct HeldBack {
    files: Vec<HeldBackFile>,
}

#[derive(Deserialize)]
struct HeldBackFile {
    path: String,
    bytes: u64,
    digest: String,
}

pub struct Fetched {
    pub nsis: PathBuf,
    pub resources: PathBuf,
    pub std_utils: Vec<u8>,
}

pub fn sri(algorithm: &str, bytes: &[u8]) -> Result<String> {
    let digest = match algorithm {
        "sha256" => STANDARD.encode(Sha256::digest(bytes)),
        "sha512" => STANDARD.encode(Sha512::digest(bytes)),
        other => bail!("{other} is not a digest this build checks"),
    };
    Ok(format!("{algorithm}-{digest}"))
}

pub fn verify(what: &str, bytes: &[u8], pin: &str) -> Result<()> {
    let (algorithm, _) = pin
        .split_once('-')
        .with_context(|| format!("{what}: the pin {pin} is not an SRI digest"))?;
    let found = sri(algorithm, bytes)?;
    if found != pin {
        bail!("{what}: the digest is {found}, the pin is {pin}; it is not used");
    }
    Ok(())
}

pub fn tools() -> Result<Tools> {
    serde_json::from_str(&workspace::read(TOOLS)?)
        .with_context(|| format!("{TOOLS} is not the tool list"))
}

fn unpacked_path(location: &str) -> Option<&str> {
    location.split_once("\\<unpacked>\\").map(|(_, path)| path)
}

fn std_utils_pin() -> Result<HeldBackFile> {
    let held: HeldBack = serde_json::from_str(&workspace::read(HELD_BACK)?)?;
    held.files
        .into_iter()
        .find(|file| file.path == "templates/nsis/include/StdUtils.nsh")
        .context("the held-back list does not name StdUtils.nsh")
}

// Windows drops a trailing dot, so "x." and "..." name the folder "x" and the tools folder itself.
fn plain_component(text: &str) -> bool {
    !text.is_empty()
        && !text.ends_with('.')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn tool_list_problems(tools: &[Tool], bundles: &[Bundle]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for tool in tools {
        for (what, text) in [("name", &tool.name), ("file", &tool.file)] {
            if !plain_component(text) {
                problems.push(format!(
                    "the {what} \"{text}\" is not one plain name of letters, digits, '.', '-' and '_'"
                ));
            }
            let folded = text.to_ascii_lowercase();
            if seen.contains(&folded) {
                problems.push(format!("\"{text}\" is used twice as a tool's name or file"));
            }
            seen.push(folded);
        }
    }
    for bundle in bundles {
        let count = tools
            .iter()
            .filter(|tool| tool.unpack == "7z" && tool.name == bundle.name)
            .count();
        if count != 1 {
            problems.push(format!(
                "the bundle {} is listed {count} times, not once",
                bundle.name
            ));
        }
    }
    for tool in tools {
        match (tool.unpack.as_str(), &tool.member) {
            ("7z", None) if bundles.iter().any(|bundle| bundle.name == tool.name) => {}
            ("7z", _) => problems.push(format!("{} is not a bundle {PLUGINS} names", tool.name)),
            ("tar", Some(_)) => {}
            _ => problems.push(format!(
                "{} has an unpack step this build does not know",
                tool.name
            )),
        }
    }
    let tar = tools
        .iter()
        .filter(|tool| tool.unpack == "tar" && tool.member.is_some())
        .count();
    if tar != 1 {
        problems.push(format!(
            "{tar} tools give StdUtils.nsh through tar, not one"
        ));
    }
    problems
}

pub fn fetch_all(dir: &Path, system_root: &Path, seven_zip: &Path) -> Result<Fetched> {
    let tools = tools()?;
    let plugins: Plugins = serde_json::from_str(&workspace::read(PLUGINS)?)?;
    let problems = tool_list_problems(&tools.tools, &plugins.bundles);
    if !problems.is_empty() {
        bail!(
            "{TOOLS} is refused and nothing was downloaded: it must list exactly the bundles {PLUGINS} names and the one package that gives StdUtils.nsh, each under a plain name of its own.\n{}",
            problems.join("\n")
        );
    }
    stage::fresh_dir(dir)?;
    let mut std_utils = None;
    for tool in &tools.tools {
        println!("   {}", tool.file);
        let archive = dir.join(&tool.file);
        let mut curl = spawn::command(&system_root.join("System32").join("curl.exe"));
        curl.args([
            "--disable",
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--user-agent",
            USER_AGENT,
            "--output",
        ])
        .arg(&archive)
        .arg(&tool.url);
        spawn::checked(&mut curl, &format!("curl for {}", tool.file))?;
        let bytes = fs::read(&archive)?;
        verify(&tool.file, &bytes, &tool.digest)?;
        let out = dir.join(&tool.name);
        stage::fresh_dir(&out)?;
        match (tool.unpack.as_str(), &tool.member) {
            ("7z", None) => {
                let mut unpack = spawn::command(seven_zip);
                unpack
                    .args(["x", "-y", "-bd"])
                    .arg(format!("-o{}", out.display()))
                    .arg(&archive);
                spawn::checked(&mut unpack, &format!("7z for {}", tool.file))?;
            }
            ("tar", Some(member)) => {
                let mut unpack = spawn::command(&system_root.join("System32").join("tar.exe"));
                unpack
                    .arg("-xzf")
                    .arg(&archive)
                    .arg("-C")
                    .arg(&out)
                    .arg(member);
                spawn::checked(&mut unpack, &format!("tar for {}", tool.file))?;
                let pin = std_utils_pin()?;
                let file = fs::read(out.join(member))?;
                if file.len() as u64 != pin.bytes {
                    bail!("{member}: {} bytes, the pin is {}", file.len(), pin.bytes);
                }
                verify(member, &file, &pin.digest)?;
                std_utils = Some(file);
            }
            _ => bail!("{}: an unpack step this build does not know", tool.name),
        }
        for plugin in plugins
            .plugins
            .iter()
            .filter(|plugin| plugin.bundle == tool.name)
        {
            let path = unpacked_path(&plugin.location)
                .with_context(|| format!("{PLUGINS}: {} has no unpacked path", plugin.location))?;
            let file = fs::read(out.join(path))
                .with_context(|| format!("{path} is not in {}", tool.name))?;
            verify(path, &file, &plugin.digest)?;
        }
        if let Some(bundle) = plugins
            .bundles
            .iter()
            .find(|bundle| bundle.name == tool.name)
        {
            verify(&tool.file, &bytes, &bundle.archive_digest)?;
        }
    }
    Ok(Fetched {
        nsis: dir.join("nsis-3.0.4.1"),
        resources: dir.join("nsis-resources-3.4.1"),
        std_utils: std_utils.context("no tool gave StdUtils.nsh")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digests_are_compared_in_sri_form() {
        assert_eq!(
            sri("sha256", b"abc").unwrap(),
            "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
        );
        assert_eq!(
            sri("sha512", b"abc").unwrap(),
            "sha512-3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw=="
        );
        assert!(
            verify(
                "abc",
                b"abc",
                "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
            )
            .is_ok()
        );
        assert!(
            verify(
                "abd",
                b"abd",
                "sha256-ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
            )
            .is_err()
        );
        assert!(verify("abc", b"abc", "md5-x").is_err());
        assert!(verify("abc", b"abc", "nodash").is_err());
    }

    #[test]
    fn the_bundles_are_pinned_as_electron_builder_pins_them() {
        let tools = tools().unwrap();
        let plugins: Plugins = serde_json::from_str(&workspace::read(PLUGINS).unwrap()).unwrap();
        assert_eq!(tools.tools.len(), 3);
        for bundle in &plugins.bundles {
            let tool = tools
                .tools
                .iter()
                .find(|tool| tool.name == bundle.name)
                .unwrap();
            assert_eq!(tool.digest, bundle.archive_digest);
            assert_eq!(tool.file, format!("{}.7z", bundle.name));
            assert_eq!(
                tool.url,
                format!(
                    "https://github.com/electron-userland/electron-builder-binaries/releases/download/{0}/{0}.7z",
                    bundle.name
                )
            );
            assert_eq!((tool.unpack.as_str(), tool.member.as_deref()), ("7z", None));
        }
    }

    #[test]
    fn std_utils_comes_from_the_package_the_oracle_names() {
        let tools = tools().unwrap();
        let npm = tools
            .tools
            .iter()
            .find(|tool| tool.unpack == "tar")
            .unwrap();
        let held: serde_json::Value =
            serde_json::from_str(&workspace::read(HELD_BACK).unwrap()).unwrap();
        let file = &held["files"][0];
        let (package, version) = (
            file["package"].as_str().unwrap(),
            file["version"].as_str().unwrap(),
        );
        assert_eq!(
            npm.url,
            format!("https://registry.npmjs.org/{package}/-/{package}-{version}.tgz")
        );
        assert_eq!(
            npm.member.as_deref(),
            Some("package/templates/nsis/include/StdUtils.nsh")
        );
        assert!(npm.digest.starts_with("sha512-"));
        assert_eq!(std_utils_pin().unwrap().bytes, 16329);
    }

    fn tool(name: &str, file: &str, unpack: &str, member: Option<&str>) -> Tool {
        Tool {
            name: name.to_owned(),
            file: file.to_owned(),
            url: format!("https://example.invalid/{file}"),
            digest: "sha256-x".to_owned(),
            unpack: unpack.to_owned(),
            member: member.map(str::to_owned),
        }
    }

    fn bundles() -> Vec<Bundle> {
        ["nsis-3.0.4.1", "nsis-resources-3.4.1"]
            .into_iter()
            .map(|name| Bundle {
                name: name.to_owned(),
                archive_digest: "sha256-x".to_owned(),
            })
            .collect()
    }

    fn good() -> Vec<Tool> {
        vec![
            tool("nsis-3.0.4.1", "nsis-3.0.4.1.7z", "7z", None),
            tool(
                "nsis-resources-3.4.1",
                "nsis-resources-3.4.1.7z",
                "7z",
                None,
            ),
            tool(
                "app-builder-lib-26.15.3",
                "app-builder-lib-26.15.3.tgz",
                "tar",
                Some("package/templates/nsis/include/StdUtils.nsh"),
            ),
        ]
    }

    #[test]
    fn the_pinned_tool_list_passes_the_check() {
        let plugins: Plugins = serde_json::from_str(&workspace::read(PLUGINS).unwrap()).unwrap();
        assert_eq!(
            tool_list_problems(&tools().unwrap().tools, &plugins.bundles),
            Vec::<String>::new()
        );
        assert_eq!(
            tool_list_problems(&good(), &bundles()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_tool_that_could_reach_into_another_tools_folder_is_refused() {
        let with = |extra: Tool| {
            let mut list = good();
            list.push(extra);
            list
        };
        let renamed = |at: usize, name: &str, file: &str| {
            let mut list = good();
            list[at].name = name.to_owned();
            list[at].file = file.to_owned();
            list
        };
        let cases: Vec<(&str, Vec<Tool>)> = vec![
            (
                "a fourth tool inside the bundle",
                with(tool(r"nsis-3.0.4.1\Stubs", "stubs.7z", "7z", None)),
            ),
            (
                "a fourth tool with a forward slash",
                with(tool("nsis-3.0.4.1/Stubs", "stubs.7z", "7z", None)),
            ),
            ("a tool named ..", renamed(2, "..", "x.tgz")),
            ("a tool named .", renamed(2, ".", "x.tgz")),
            ("a tool named ...", renamed(2, "...", "x.tgz")),
            (
                "a name Windows trims to a bundle's",
                renamed(2, "nsis-3.0.4.1.", "x.tgz"),
            ),
            ("a name with a space", renamed(2, "a b", "x.tgz")),
            ("a short name", renamed(2, "NSIS-3~1", "x.tgz")),
            ("an empty name", renamed(2, "", "x.tgz")),
            ("a drive in the name", renamed(2, "C:x", "x.tgz")),
            ("a file that climbs", renamed(2, "npm", r"..\x.tgz")),
            (
                "a file in another tool's folder",
                renamed(2, "npm", r"nsis-3.0.4.1\x.tgz"),
            ),
            (
                "a name that is a bundle's in other case",
                renamed(2, "NSIS-3.0.4.1", "x.tgz"),
            ),
            (
                "a file named like another tool",
                renamed(2, "npm", "nsis-resources-3.4.1"),
            ),
            (
                "a file named like another file",
                renamed(2, "npm", "nsis-3.0.4.1.7z"),
            ),
            (
                "a second tar tool",
                with(tool("other", "other.tgz", "tar", Some("package/x"))),
            ),
            (
                "a bundle the oracle does not name",
                renamed(1, "nsis-resources-3.4.2", "nsis-resources-3.4.2.7z"),
            ),
            ("a bundle missing", good().into_iter().skip(1).collect()),
            (
                "a bundle twice",
                with(tool("nsis-3.0.4.1", "again.7z", "7z", None)),
            ),
            ("no tar tool", good().into_iter().take(2).collect()),
            (
                "an unknown unpack step",
                with(tool("other", "other.zip", "zip", None)),
            ),
        ];
        for (what, list) in cases {
            assert_ne!(
                tool_list_problems(&list, &bundles()),
                Vec::<String>::new(),
                "{what}"
            );
        }
    }

    #[test]
    fn every_plugin_has_a_path_inside_its_bundle() {
        let plugins: Plugins = serde_json::from_str(&workspace::read(PLUGINS).unwrap()).unwrap();
        assert_eq!(
            unpacked_path("{c}\\nsis-3.0.4.1\\<unpacked>\\Bin\\makensis.exe"),
            Some("Bin\\makensis.exe")
        );
        for plugin in &plugins.plugins {
            let path = unpacked_path(&plugin.location).unwrap();
            assert!(!path.contains(".."), "{path}");
            assert!(plugin.digest.starts_with("sha256-"));
        }
    }
}
