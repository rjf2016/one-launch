#![forbid(unsafe_code)]

mod check;
mod installer;
mod lints;
mod notices;
mod oracle;
mod secrets;
mod spawn;
mod tools;
mod workspace;

use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask check [--tier 0|1] | notices | installer";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> anyhow::Result<()> {
    match args.split_first() {
        Some((command, rest)) if command == "check" => check::run(rest),
        Some((command, rest)) if command == "notices" => notices::run(rest),
        Some((command, rest)) if command == "installer" => installer::run(rest),
        _ => anyhow::bail!(USAGE),
    }
}
