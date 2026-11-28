use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::spawn;

const STARTUP_ENV: [&str; 5] = ["SystemRoot", "SystemDrive", "windir", "TEMP", "TMP"];

pub fn error_lines(stderr: &str) -> Vec<String> {
    stderr
        .split('\n')
        .map(str::trim)
        .filter(|line| {
            line.get(..6)
                .is_some_and(|head| head.eq_ignore_ascii_case("error:"))
        })
        .map(str::to_owned)
        .collect()
}

pub fn compile(
    makensis: &Path,
    nsisdir: &Path,
    cwd: &Path,
    args: &[String],
    script: &str,
) -> Result<()> {
    let mut command = spawn::command(makensis);
    command
        .args(args)
        .current_dir(cwd)
        .env("NSISDIR", nsisdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().context("could not start makensis")?;
    let mut stdin = child.stdin.take().context("makensis has no stdin")?;
    let script = script.as_bytes().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&script));
    let output = child
        .wait_with_output()
        .context("makensis did not finish")?;
    writer
        .join()
        .map_err(|_| anyhow::anyhow!("the script writer panicked"))?
        .context("could not write the script to makensis")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        bail!("makensis failed ({})\n{stdout}\n{stderr}", output.status);
    }
    let errors = error_lines(&stderr);
    if !errors.is_empty() {
        bail!("makensis printed errors\n{}\n{stdout}", errors.join("\n"));
    }
    Ok(())
}

pub fn startup_env(lookup: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = STARTUP_ENV
        .iter()
        .filter_map(|name| lookup(name).map(|value| ((*name).to_owned(), value)))
        .collect();
    env.push(("__COMPAT_LAYER".to_owned(), "RunAsInvoker".to_owned()));
    env
}

pub fn write_uninstaller(installer: &Path, uninstaller: &Path, limit: Duration) -> Result<()> {
    let mut command = spawn::command(installer);
    command
        .env_clear()
        .envs(startup_env(&spawn::env))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = installer.parent() {
        command.current_dir(dir);
    }
    let mut child = command
        .spawn()
        .context("could not start the uninstaller writer")?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > limit {
            child.kill().ok();
            child.wait().ok();
            bail!(
                "the uninstaller writer ran past {} s and was ended",
                limit.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        bail!("the uninstaller writer exited with {status}");
    }
    let size = std::fs::metadata(uninstaller)
        .map(|meta| meta.len())
        .context("the uninstaller writer wrote no uninstaller")?;
    if size == 0 {
        bail!("the uninstaller writer wrote an empty uninstaller");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lines_that_start_with_error_fail_a_pass() {
        let stderr = "warning 6000: x\r\n  Error: disk full\r\nerror: also\nNo Error: here\n";
        assert_eq!(error_lines(stderr), ["Error: disk full", "error: also"]);
        assert!(error_lines("").is_empty());
    }

    #[test]
    fn the_writer_gets_the_compat_layer_and_only_what_windows_needs() {
        let lookup = |name: &str| match name {
            "SystemRoot" => Some("C:\\Windows".to_owned()),
            "TEMP" => Some("C:\\T".to_owned()),
            "GITHUB_TOKEN" | "PATH" => Some("nope".to_owned()),
            _ => None,
        };
        assert_eq!(
            startup_env(&lookup),
            [
                ("SystemRoot".to_owned(), "C:\\Windows".to_owned()),
                ("TEMP".to_owned(), "C:\\T".to_owned()),
                ("__COMPAT_LAYER".to_owned(), "RunAsInvoker".to_owned()),
            ]
        );
    }
}
