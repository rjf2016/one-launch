use anyhow::{Context, Result, bail};

use super::lang;

pub const APP_GUID: &str = "37275e3e-77ba-54aa-bc32-31551d28dc0d";
const PRODUCT_NAME: &str = "One Launch";
const DESCRIPTION: &str = "Launch any game, from any launcher, on any account.";
const COPYRIGHT: &str = "Copyright © 2026 rjf2016";
const COMPANY: &str = "rjf2016";
const PACKAGE_NAME: &str = "one-launch";
const FLAGS: [&str; 7] = [
    "updated",
    "force-run",
    "keep-shortcuts",
    "no-desktop-shortcut",
    "delete-app-data",
    "allusers",
    "currentuser",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Uninstaller,
    Installer,
}

pub struct Build {
    pub version: String,
    pub project: String,
    pub dist: String,
    pub icon: String,
    pub archive_sha512_hex: String,
    pub unpacked_bytes: u64,
}

impl Build {
    pub fn installer_name(&self) -> String {
        format!("OneLaunch-{}-setup.exe", self.version)
    }

    pub fn installer_path(&self) -> String {
        format!("{}\\{}", self.dist, self.installer_name())
    }

    pub fn uninstaller_path(&self) -> String {
        format!(
            "{}\\OneLaunch-{}-setup.__uninstaller.exe",
            self.dist, self.version
        )
    }

    pub fn archive_name(&self) -> String {
        format!("{PACKAGE_NAME}-{}-x64.nsis.7z", self.version)
    }

    pub fn archive_path(&self) -> String {
        format!("{}\\{}", self.dist, self.archive_name())
    }
}

pub struct HeaderPaths {
    pub templates: String,
    pub plugins: String,
    pub messages: String,
    pub assisted_messages: String,
    pub include_dir: String,
}

pub fn escape(value: &str) -> String {
    let value = value.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let mut escaped = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' if chars.peek() != Some(&'{') => escaped.push_str("$$"),
            '"' => escaped.push_str("$\\\""),
            c => escaped.push(c),
        }
    }
    escaped
}

pub fn kib_ceil(bytes: u64) -> u64 {
    bytes.div_ceil(1024)
}

pub fn kib_round(bytes: u64) -> u64 {
    (bytes + 512) / 1024
}

pub fn windows_version(version: &str) -> Result<String> {
    let mut parts = version.split('.');
    let mut numbers = Vec::new();
    for at in 0..3 {
        let part = parts.next().unwrap_or("0");
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            bail!("{version}: part {} is not a number", at + 1);
        }
        numbers.push(digits.parse::<u64>().context("a version part")?);
    }
    Ok(format!("{}.{}.{}.0", numbers[0], numbers[1], numbers[2]))
}

pub fn defines(build: &Build, pass: Pass) -> Vec<(String, Option<String>)> {
    let some = |value: &str| Some(value.to_owned());
    let mut defines: Vec<(&str, Option<String>)> = vec![
        ("APP_ID", some("dev.onelaunch.app")),
        ("APP_GUID", some(APP_GUID)),
        ("UNINSTALL_APP_KEY", some(APP_GUID)),
        ("PRODUCT_NAME", some(PRODUCT_NAME)),
        ("PRODUCT_FILENAME", some("OneLaunch")),
        ("APP_FILENAME", some("OneLaunch")),
        ("APP_DESCRIPTION", some(DESCRIPTION)),
        ("VERSION", some(&build.version)),
        ("PROJECT_DIR", some(&build.project)),
        (
            "BUILD_RESOURCES_DIR",
            Some(format!("{}\\installer", build.project)),
        ),
        ("APP_PACKAGE_NAME", some(PACKAGE_NAME)),
        ("MUI_ICON", some(&build.icon)),
        ("MUI_UNICON", some(&build.icon)),
        ("APP_64", Some(build.archive_path())),
        ("APP_64_NAME", Some(build.archive_name())),
        ("APP_64_HASH", some(&build.archive_sha512_hex)),
        (
            "APP_64_UNPACKED_SIZE",
            Some(kib_ceil(build.unpacked_bytes).to_string()),
        ),
        ("COMPANY_NAME", some(COMPANY)),
        (
            "APP_INSTALLER_STORE_FILE",
            some("one-launch-updater\\installer.exe"),
        ),
        ("COMPRESSION_METHOD", some("7z")),
        ("MULTIUSER_INSTALLMODE_ALLOW_ELEVATION", None),
        ("INSTALL_MODE_PER_ALL_USERS_REQUIRED", None),
        ("allowToChangeInstallationDirectory", None),
        ("SHORTCUT_NAME", some(PRODUCT_NAME)),
        (
            "UNINSTALL_DISPLAY_NAME",
            Some(format!("{PRODUCT_NAME} {}", build.version)),
        ),
        (
            "MUI_WELCOMEFINISHPAGE_BITMAP",
            some("${NSISDIR}\\Contrib\\Graphics\\Wizard\\nsis3-metro.bmp"),
        ),
        (
            "MUI_UNWELCOMEFINISHPAGE_BITMAP",
            some("${NSISDIR}\\Contrib\\Graphics\\Wizard\\nsis3-metro.bmp"),
        ),
        (
            "ESTIMATED_SIZE",
            Some(kib_round(build.unpacked_bytes).to_string()),
        ),
        ("COMPRESS", some("auto")),
    ];
    if pass == Pass::Uninstaller {
        defines.push(("BUILD_UNINSTALLER", None));
    }
    defines.push(("UNINSTALLER_OUT_FILE", Some(build.uninstaller_path())));
    defines
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

pub fn commands(build: &Build) -> Result<Vec<(String, String)>> {
    let key = |name: &str, value: &str| {
        (
            "VIAddVersionKey".to_owned(),
            format!("/LANG=1033 {name} \"{}\"", escape(value)),
        )
    };
    Ok(vec![
        (
            "OutFile".to_owned(),
            format!("\"{}\"", build.installer_path()),
        ),
        (
            "VIProductVersion".to_owned(),
            windows_version(&build.version)?,
        ),
        key("ProductName", PRODUCT_NAME),
        key("ProductVersion", &build.version),
        key("LegalCopyright", COPYRIGHT),
        key("FileDescription", DESCRIPTION),
        key("FileVersion", &build.version),
        key("CompanyName", COMPANY),
        ("Unicode".to_owned(), "true".to_owned()),
        ("SetCompressor".to_owned(), "zlib".to_owned()),
    ])
}

pub fn makensis_args(
    defines: &[(String, Option<String>)],
    commands: &[(String, String)],
) -> Vec<String> {
    let mut args = vec![
        "-WX".to_owned(),
        "-INPUTCHARSET".to_owned(),
        "UTF8".to_owned(),
    ];
    for (name, value) in defines {
        args.push(match value {
            None => format!("-D{name}"),
            Some(value) => format!("-D{name}={}", escape(value)),
        });
    }
    for (name, value) in commands {
        args.push(format!("-X{name} {value}"));
    }
    args.push("-".to_owned());
    args
}

fn flag_variable(flag: &str) -> String {
    let base = match flag {
        "allusers" => "isForAllUsers".to_owned(),
        "currentuser" => "isForCurrentUser".to_owned(),
        _ => {
            let mut chars = flag.chars();
            let first = chars.next().map(|c| c.to_ascii_uppercase());
            format!(
                "is{}{}",
                first.into_iter().collect::<String>(),
                chars.as_str()
            )
        }
    };
    let mut name = String::new();
    let mut upper = false;
    for c in base.chars() {
        if c == '-' {
            upper = true;
        } else if upper {
            name.push(c.to_ascii_uppercase());
            upper = false;
        } else {
            name.push(c);
        }
    }
    name
}

pub fn header(paths: &HeaderPaths) -> String {
    let mut lines = vec![
        format!("!include \"{}\\include\\StdUtils.nsh\"", paths.templates),
        format!("!addincludedir \"{}\\include\"", paths.templates),
    ];
    for flag in FLAGS {
        let variable = flag_variable(flag);
        lines.push(format!(
            "!macro _{variable} _a _b _t _f\n  ${{StdUtils.TestParameter}} $R9 \"{flag}\"\n  StrCmp \"$R9\" \"true\" `${{_t}}` `${{_f}}`\n!macroend\n!define {variable} `\"\" {variable} \"\"`\n"
        ));
    }
    lines.push("!macro addLangs".to_owned());
    lines.push(format!("  {}", lang::add_langs().join("\n  ")));
    lines.push("!macroend\n".to_owned());
    lines.push(format!(
        "!addplugindir /x86-unicode \"{}\\x86-unicode\"",
        paths.plugins
    ));
    lines.push(format!("!include \"{}\"", paths.messages));
    lines.push(format!("!include \"{}\"", paths.assisted_messages));
    lines.push(format!("!addincludedir \"{}\"", paths.include_dir));
    lines.push(format!("!include \"{}\\installer.nsh\"", paths.include_dir));
    format!("{}\n", lines.join("\n"))
}

pub fn script(header: &str, installer_nsi: &str, licence: Option<&str>) -> String {
    let mut before = Vec::new();
    if let Some(licence) = licence {
        before.push("!macro licensePage".to_owned());
        before.push(format!("  !insertmacro MUI_PAGE_LICENSE \"{licence}\""));
        before.push("!macroend\n".to_owned());
    }
    format!("{header}{}\n{installer_nsi}", before.join("\n"))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::workspace;

    fn upstream_defines() -> Value {
        serde_json::from_str(&workspace::read("installer/upstream/defines.json").unwrap()).unwrap()
    }

    fn placeholder_build() -> Build {
        Build {
            version: "1.0.0-beta.3".to_owned(),
            project: "{project}".to_owned(),
            dist: "{dist}".to_owned(),
            icon: "{icon}".to_owned(),
            archive_sha512_hex: "{archive-sha512-hex-upper}".to_owned(),
            unpacked_bytes: 1500,
        }
    }

    #[test]
    fn the_escape_rule_is_electron_builders() {
        assert_eq!(escape("a\r\nb\nc\rd"), "a b c d");
        assert_eq!(escape("$x ${NSISDIR} $"), "$$x ${NSISDIR} $$");
        assert_eq!(escape("say \"hi\""), "say $\\\"hi$\\\"");
    }

    #[test]
    fn sizes_round_as_electron_builder_rounds_them() {
        assert_eq!((kib_ceil(1), kib_round(1)), (1, 0));
        assert_eq!((kib_ceil(1024), kib_round(1024)), (1, 1));
        assert_eq!((kib_ceil(1025), kib_round(1535)), (2, 1));
        assert_eq!(kib_round(1536), 2);
        assert_eq!(kib_round(512), 1);
    }

    #[test]
    fn the_windows_version_keeps_three_numbers_and_a_zero() {
        assert_eq!(windows_version("1.0.0-beta.4").unwrap(), "1.0.0.0");
        assert_eq!(windows_version("2.13.7").unwrap(), "2.13.7.0");
        assert_eq!(windows_version("3").unwrap(), "3.0.0.0");
        assert!(windows_version("v1.0.0").is_err());
    }

    #[test]
    fn the_defines_follow_upstream_in_name_order_and_value() {
        let upstream = upstream_defines();
        let generated = defines(&placeholder_build(), Pass::Installer);
        let expected = upstream["defines"].as_array().unwrap();
        assert_eq!(generated.len(), expected.len());
        for ((name, value), want) in generated.iter().zip(expected) {
            assert_eq!(name, want["name"].as_str().unwrap());
            let want = want["value"].as_str().map(|value| match value {
                "{project}\\build" => "{project}\\installer".to_owned(),
                "{ceil(unpacked-bytes/1024)}" => "2".to_owned(),
                "{round(unpacked-bytes/1024)}" => "1".to_owned(),
                value => value.to_owned(),
            });
            assert_eq!(value, &want, "{name}");
        }
    }

    #[test]
    fn the_build_values_follow_their_rules() {
        let build = Build {
            version: "1.0.0-beta.4".to_owned(),
            project: "D:\\a\\repo".to_owned(),
            dist: "D:\\a\\repo\\target\\installer\\out".to_owned(),
            icon: "D:\\a\\repo\\assets\\icons\\app.ico".to_owned(),
            archive_sha512_hex: "AB01".to_owned(),
            unpacked_bytes: 10 * 1024 * 1024 + 1,
        };
        let generated = defines(&build, Pass::Installer);
        let value = |name: &str| {
            generated
                .iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, value)| value.clone())
                .unwrap()
        };
        assert_eq!(value("UNINSTALL_DISPLAY_NAME"), "One Launch 1.0.0-beta.4");
        assert_eq!(value("APP_64_NAME"), "one-launch-1.0.0-beta.4-x64.nsis.7z");
        assert_eq!(
            value("APP_64"),
            "D:\\a\\repo\\target\\installer\\out\\one-launch-1.0.0-beta.4-x64.nsis.7z"
        );
        assert_eq!(value("APP_64_UNPACKED_SIZE"), "10241");
        assert_eq!(value("ESTIMATED_SIZE"), "10240");
        assert_eq!(value("MUI_ICON"), value("MUI_UNICON"));
        assert_eq!(
            value("UNINSTALLER_OUT_FILE"),
            "D:\\a\\repo\\target\\installer\\out\\OneLaunch-1.0.0-beta.4-setup.__uninstaller.exe"
        );
        let commands = commands(&build).unwrap();
        assert_eq!(commands[1].1, "1.0.0.0");
        assert_eq!(
            commands[0].1,
            "\"D:\\a\\repo\\target\\installer\\out\\OneLaunch-1.0.0-beta.4-setup.exe\""
        );
    }

    #[test]
    fn the_uninstaller_pass_adds_build_uninstaller_before_the_out_file() {
        let generated = defines(&placeholder_build(), Pass::Uninstaller);
        let names: Vec<&str> = generated.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names[names.len() - 3..],
            ["COMPRESS", "BUILD_UNINSTALLER", "UNINSTALLER_OUT_FILE"]
        );
        assert_eq!(generated[generated.len() - 2].1, None);
    }

    #[test]
    fn the_makensis_arguments_are_upstreams() {
        let build = placeholder_build();
        let args = makensis_args(
            &defines(&build, Pass::Installer),
            &commands(&build).unwrap(),
        );
        let expected: Vec<String> = upstream_defines()["makensisArgs"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| {
                arg.as_str()
                    .unwrap()
                    .replace("{project}\\build", "{project}\\installer")
                    .replace("{ceil(unpacked-bytes/1024)}", "2")
                    .replace("{round(unpacked-bytes/1024)}", "1")
            })
            .collect();
        assert_eq!(args, expected);
    }

    #[test]
    fn the_commands_are_upstreams() {
        let upstream = upstream_defines();
        let commands = commands(&placeholder_build()).unwrap();
        let want = &upstream["commands"];
        assert_eq!(
            commands[0],
            (
                "OutFile".to_owned(),
                want["OutFile"].as_str().unwrap().to_owned()
            )
        );
        assert_eq!(commands[1].1, want["VIProductVersion"].as_str().unwrap());
        let keys: Vec<&str> = want["VIAddVersionKey"]
            .as_array()
            .unwrap()
            .iter()
            .map(|key| key.as_str().unwrap())
            .collect();
        let generated: Vec<&str> = commands[2..8].iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(generated, keys);
        assert_eq!(commands[8], ("Unicode".to_owned(), "true".to_owned()));
        assert_eq!(commands[9], ("SetCompressor".to_owned(), "zlib".to_owned()));
    }

    #[test]
    fn the_flag_names_are_upstreams() {
        let names: Vec<String> = FLAGS.iter().map(|flag| flag_variable(flag)).collect();
        assert_eq!(
            names,
            [
                "isUpdated",
                "isForceRun",
                "isKeepShortcuts",
                "isNoDesktopShortcut",
                "isDeleteAppData",
                "isForAllUsers",
                "isForCurrentUser"
            ]
        );
        let upstream: Vec<String> = upstream_defines()["flags"]["names"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(upstream, FLAGS);
    }

    #[test]
    fn the_header_is_the_one_nsis_target_writes() {
        let header = header(&HeaderPaths {
            templates: "T".to_owned(),
            plugins: "R\\plugins".to_owned(),
            messages: "W\\messages.nsh".to_owned(),
            assisted_messages: "W\\assistedMessages.nsh".to_owned(),
            include_dir: "P\\installer".to_owned(),
        });
        let flag = |variable: &str, flag: &str| {
            format!(
                "!macro _{variable} _a _b _t _f\n  ${{StdUtils.TestParameter}} $R9 \"{flag}\"\n  StrCmp \"$R9\" \"true\" `${{_t}}` `${{_f}}`\n!macroend\n!define {variable} `\"\" {variable} \"\"`\n\n"
            )
        };
        let mut want =
            String::from("!include \"T\\include\\StdUtils.nsh\"\n!addincludedir \"T\\include\"\n");
        for (variable, name) in [
            ("isUpdated", "updated"),
            ("isForceRun", "force-run"),
            ("isKeepShortcuts", "keep-shortcuts"),
            ("isNoDesktopShortcut", "no-desktop-shortcut"),
            ("isDeleteAppData", "delete-app-data"),
            ("isForAllUsers", "allusers"),
            ("isForCurrentUser", "currentuser"),
        ] {
            want.push_str(&flag(variable, name));
        }
        want.push_str("!macro addLangs\n  !insertmacro MUI_LANGUAGE \"English\"\n  !insertmacro MUI_LANGUAGE \"German\"\n");
        assert!(header.starts_with(&want), "{header}");
        assert!(header.ends_with(
            "  !insertmacro MUI_LANGUAGE \"Vietnamese\"\n!macroend\n\n!addplugindir /x86-unicode \"R\\plugins\\x86-unicode\"\n!include \"W\\messages.nsh\"\n!include \"W\\assistedMessages.nsh\"\n!addincludedir \"P\\installer\"\n!include \"P\\installer\\installer.nsh\"\n"
        ));
    }

    #[test]
    fn the_scripts_put_the_licence_page_before_installer_nsi_on_pass_two_only() {
        assert_eq!(script("H\n", "NSI", None), "H\n\nNSI");
        assert_eq!(
            script("H\n", "NSI", Some("L\\license.txt")),
            "H\n!macro licensePage\n  !insertmacro MUI_PAGE_LICENSE \"L\\license.txt\"\n!macroend\n\nNSI"
        );
    }
}
