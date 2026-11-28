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
