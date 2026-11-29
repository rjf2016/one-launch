use std::path::Path;
use std::process::{Command, Output};

use anyhow::{Context, Result, bail};

#[allow(
    clippy::disallowed_methods,
    reason = "xtask starts the installer build's tools on a GitHub-hosted runner"
)]
pub fn command(program: &Path) -> Command {
    Command::new(program)
}

#[allow(
    clippy::disallowed_methods,
    reason = "the installer build reads the runner's environment, and the release command the owner's three paths"
)]
pub fn env(name: &str) -> Option<String> {
    std::env::var_os(name).and_then(|value| value.into_string().ok())
}

pub fn checked(command: &mut Command, what: &str) -> Result<Output> {
    let output = command
        .output()
        .with_context(|| format!("could not start {what}"))?;
    if !output.status.success() {
        bail!(
            "{what} failed ({})\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output)
}
