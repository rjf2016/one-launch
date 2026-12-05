use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

pub const TEMPLATES: &str = "installer/nsis";
pub const UPSTREAM_TEMPLATES: &str = "installer/upstream/templates";
pub const INCLUDE: &str = "installer/installer.nsh";
pub const UPSTREAM_INCLUDE: &str = "installer/upstream/installer.nsh";
// All preInit may hold: the installer leaves the folder it was started in, which may be the old install folder that the old uninstaller is about to remove.
const PRE_INIT: &str = "SetOutPath $TEMP";
const FORBIDDEN: [&str; 9] = [
    "nsexec",
    "cmd.exe",
    "\"$cmdpath\"",
    "powershell",
    "tasklist",
    "taskkill",
    "win32_process",
    "ciminstance",
    "wmi",
];

pub fn tree(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    walk(dir, "", &mut files)?;
    Ok(files)
}

fn walk(dir: &Path, prefix: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let entries = fs::read_dir(dir).with_context(|| format!("could not list {}", dir.display()))?;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}{name}");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(&entry.path(), &format!("{relative}/"), files)?;
        } else if kind.is_file() {
            files.insert(relative, fs::read(entry.path())?);
        } else {
            bail!("{relative} is neither a file nor a folder");
        }
    }
    Ok(())
}

pub fn tree_differences(
    copy: &BTreeMap<String, Vec<u8>>,
    upstream: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    for (path, bytes) in upstream {
        match copy.get(path) {
            None => problems.push(format!("{path}: in upstream, not in the copy")),
            Some(found) if found != bytes => {
                problems.push(format!("{path}: differs from upstream"))
            }
            Some(_) => {}
        }
    }
    for path in copy.keys() {
        if !upstream.contains_key(path) {
            problems.push(format!("{path}: in the copy, not in upstream"));
        }
    }
    problems
}

pub fn include_problems(include: &[u8], upstream: &[u8]) -> Vec<String> {
    let Some(added) = include.strip_prefix(upstream) else {
        return vec!["it does not begin with the upstream installer.nsh".to_owned()];
    };
    let added = String::from_utf8_lossy(added);
    let mut problems = Vec::new();
    let lower = added
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    for word in FORBIDDEN {
        if lower.contains(word) {
            problems.push(format!("the added block mentions {word}"));
        }
    }
    let mut depth: Vec<&str> = Vec::new();
    let mut check_app_running = 0;
    let mut pre_init = 0;
    let mut in_pre_init = false;
    for line in added.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let word = line.split_whitespace().next().unwrap_or_default();
        let name = line.split_whitespace().nth(1).unwrap_or_default();
        if word.eq_ignore_ascii_case("Var") {
            problems.push(format!("the added block declares a variable: {line}"));
        }
        if word == "System::Call" {
            let callee = line
                .trim_start_matches("System::Call")
                .trim()
                .trim_matches(['\'', '"']);
            let allowed = callee.starts_with('*')
                || callee.starts_with("kernel32::")
                || callee.starts_with("user32::");
            if !allowed {
                problems.push(format!(
                    "the added block calls outside kernel32 and user32: {line}"
                ));
            }
        }
        if in_pre_init && word != "!macroend" && line != PRE_INIT {
            problems.push(format!("preInit does more than {PRE_INIT}: {line}"));
        }
        match word {
            "!macro" | "Function" => {
                let helper = name.starts_with("ol") || name.starts_with("un.ol");
                if name == "customCheckAppRunning" {
                    check_app_running += 1;
                } else if word == "!macro" && name == "preInit" {
                    pre_init += 1;
                    in_pre_init = true;
                } else if !helper {
                    problems.push(format!("the added block defines {name}"));
                }
                if !depth.is_empty() {
                    problems.push(format!("{name} is defined inside another block"));
                }
                depth.push(word);
            }
            "!macroend" | "FunctionEnd" => {
                in_pre_init = false;
                if depth.pop().is_none() {
                    problems.push(format!("{word} closes nothing"));
                }
            }
            "!ifdef" | "!else" | "!endif" => {}
            "!define" if depth.is_empty() && name.starts_with("OL_") => {}
            _ if depth.is_empty() => {
                problems.push(format!(
                    "the added block runs {line} outside a macro or function"
                ));
            }
            _ => {}
        }
    }
    if check_app_running != 1 {
        problems.push(format!(
            "customCheckAppRunning is defined {check_app_running} times"
        ));
    }
    if pre_init > 1 {
        problems.push(format!("preInit is defined {pre_init} times"));
    }
    problems
}

pub fn licence_page(licence: &str) -> Result<String> {
    let own = licence.replace("\r\n", "\n").replace('\r', "\n");
    let own = own.trim();
    if !own.is_ascii() {
        bail!("LICENSE is not plain ASCII");
    }
    Ok(format!(
        "{own}\n\n----\n\nOne Launch includes third-party software. The licences are installed next to\nOneLaunch.exe: THIRD-PARTY-NOTICES.txt.\n"
    ))
}

pub fn copy_tree(files: &BTreeMap<String, Vec<u8>>, to: &Path) -> Result<()> {
    for (path, bytes) in files {
        let target = to.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, bytes).with_context(|| format!("could not write {path}"))?;
    }
    Ok(())
}

pub fn fresh_dir(dir: &Path) -> Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir).with_context(|| format!("could not empty {}", dir.display()))?;
    }
    fs::create_dir_all(dir).with_context(|| format!("could not make {}", dir.display()))
}

pub fn unpacked_bytes(dir: &Path) -> Result<u64> {
    Ok(tree(dir)?.values().map(|bytes| bytes.len() as u64).sum())
}

pub fn pack_args(archive: &str) -> Vec<String> {
    [
        "a", "-bd", "-mx=9", "-md=1m", "-mtc=off", "-ms=off", "-mtm=off", "-mta=off", archive, ".",
    ]
    .map(str::to_owned)
    .to_vec()
}

pub fn upper_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace;

    fn map(entries: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
        entries
            .iter()
            .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
            .collect()
    }

    #[test]
    fn the_templates_are_upstreams_byte_for_byte() {
        let root = workspace::root();
        let copy = tree(&root.join(TEMPLATES)).unwrap();
        let upstream = tree(&root.join(UPSTREAM_TEMPLATES)).unwrap();
        assert_eq!(tree_differences(&copy, &upstream), Vec::<String>::new());
        assert_eq!(copy.len(), 23);
        assert!(!copy.contains_key("include/StdUtils.nsh"));
    }

    #[test]
    fn a_changed_a_missing_and_an_extra_template_each_fail() {
        let upstream = map(&[("a.nsh", b"x"), ("include/b.nsh", b"y")]);
        let copy = map(&[("a.nsh", b"z"), ("c.nsh", b"w")]);
        assert_eq!(
            tree_differences(&copy, &upstream),
            [
                "a.nsh: differs from upstream",
                "include/b.nsh: in upstream, not in the copy",
                "c.nsh: in the copy, not in upstream",
            ]
        );
    }

    #[test]
    fn installer_nsh_is_the_upstream_one_then_the_check_and_the_way_out_of_the_old_folder() {
        let root = workspace::root();
        let include = fs::read(root.join(INCLUDE)).unwrap();
        let upstream = fs::read(root.join(UPSTREAM_INCLUDE)).unwrap();
        assert_eq!(include_problems(&include, &upstream), Vec::<String>::new());
        let added = String::from_utf8_lossy(&include[upstream.len()..]).into_owned();
        assert!(added.contains("!macro preInit\n  SetOutPath $TEMP\n!macroend\n"));
        assert!(added.contains("!define OL_QUIT_ASKED 0x8003\n"));
        assert!(added.contains("PostMessageW(i R1, i ${OL_QUIT_ASKED}, i 0, i 0)"));
        assert!(!added.contains("0x0010"));
        assert!(added.contains("FindWindowExW(i -3, i R0, w \"OneLaunch.Instance\", i 0)"));
        assert!(added.contains("kernel32::ProcessIdToSessionId(i R7, *i .r0) i.R4"));
        assert!(added.contains("kernel32::ProcessIdToSessionId(i R5, *i .r1) i.R4"));
        assert!(added.contains(
            "  Push $installMode\n  !ifdef BUILD_UNINSTALLER\n    Call un.olLookForApp\n"
        ));
        assert!(added.contains(
            "  StrCmp $1 \"all\" 0 olLook_snapshot\n\n  olLook_everySession:\n  StrCpy $0 \"\"\n"
        ));
    }

    #[test]
    fn an_include_that_strays_is_caught() {
        let upstream = b"!macro customInit\n!macroend\n".as_slice();
        let with = |added: &str| [upstream, added.as_bytes()].concat();
        assert!(!include_problems(b"!macro other\n", upstream).is_empty());
        assert!(!include_problems(&with(""), upstream).is_empty());
        let good = "!macro customCheckAppRunning\n  Sleep 1\n!macroend\n";
        assert_eq!(
            include_problems(&with(good), upstream),
            Vec::<String>::new()
        );
        let leaving = "!macro preInit\n  SetOutPath $TEMP\n!macroend\n";
        assert_eq!(
            include_problems(&with(&format!("{leaving}{good}")), upstream),
            Vec::<String>::new()
        );
        for bad in [
            format!("{leaving}{leaving}{good}"),
            format!("!macro preInit\n  SetOutPath $INSTDIR\n!macroend\n{good}"),
            format!("!macro preInit\n  SetOutPath $TEMP\n  Sleep 1\n!macroend\n{good}"),
            format!("Function preInit\n  SetOutPath $TEMP\nFunctionEnd\n{good}"),
            leaving.to_owned(),
        ] {
            assert!(!include_problems(&with(&bad), upstream).is_empty(), "{bad}");
        }
        for bad in [
            "!macro customCheckAppRunning\n  nsExec::Exec `x`\n!macroend\n",
            "!macro customCheckAppRunning\n  ExecWait 'tasklist'\n!macroend\n",
            "!macro customCheckAppRunning\n!macroend\n!macro customUnInit\n!macroend\n",
            "!macro customCheckAppRunning\n!macroend\nSleep 1\n",
            "!macro customCheckAppRunning\n  System::Call 'advapi32::X()'\n!macroend\n",
            "!macro customCheckAppRunning\n  Var /GLOBAL x\n!macroend\n",
            "!define OTHER 1\n!macro customCheckAppRunning\n!macroend\n",
            "!macro customCheckAppRunning\n!macroend\n!macro customCheckAppRunning\n!macroend\n",
        ] {
            assert!(!include_problems(&with(bad), upstream).is_empty(), "{bad}");
        }
    }

    #[test]
    fn the_licence_page_is_the_licence_then_where_the_notices_are() {
        let page = licence_page("MIT License\r\n\r\nText.\r\n\r\n").unwrap();
        assert_eq!(
            page,
            "MIT License\n\nText.\n\n----\n\nOne Launch includes third-party software. The licences are installed next to\nOneLaunch.exe: THIRD-PARTY-NOTICES.txt.\n"
        );
        assert!(licence_page("Café").is_err());
        let real = licence_page(&workspace::read("LICENSE").unwrap()).unwrap();
        assert!(real.starts_with("MIT License\n"));
        assert!(!real.contains("electron") && !real.contains("chromium"));
    }

    #[test]
    fn the_archive_switches_are_electron_builders() {
        assert_eq!(
            pack_args("out.7z").join(" "),
            "a -bd -mx=9 -md=1m -mtc=off -ms=off -mtm=off -mta=off out.7z ."
        );
    }

    #[test]
    fn hex_is_upper_case() {
        assert_eq!(upper_hex(&[0xab, 0x01, 0xff]), "AB01FF");
    }
}
