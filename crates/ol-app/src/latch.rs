pub const INSTALLED_BUILD_SWITCHES: [(&str, &str); 3] = [
    ("ONELAUNCH_INSTALLED_BUILD", "1"),
    ("GITHUB_ACTIONS", "true"),
    ("RUNNER_ENVIRONMENT", "github-hosted"),
];

pub fn installed_build(read: impl Fn(&str) -> Option<String>) -> bool {
    INSTALLED_BUILD_SWITCHES
        .iter()
        .all(|(name, value)| read(name).as_deref() == Some(*value))
}

pub const GENERATED: &str = "installed_build.rs";

pub fn generated_file(installed: bool, fake: bool) -> Result<String, &'static str> {
    if installed && fake {
        return Err(
            "An installed build never carries the fake launchers: build it without the feature fake.",
        );
    }
    Ok(format!("pub const INSTALLED: bool = {installed};\n"))
}
