#![forbid(unsafe_code)]

mod check;
mod installer;
mod lints;
mod notices;
mod oracle;
#[cfg(feature = "release")]
mod release;
mod secrets;
mod spawn;
mod tools;
mod workspace;

use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask check [--tier 0|1] | notices | installer | sign-manifest | verify-manifest | verify-tag | release";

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
        Some((command, rest)) if command == "sign-manifest" => sign_manifest(rest),
        Some((command, rest)) if command == "verify-manifest" => verify_manifest(rest),
        Some((command, rest)) if command == "verify-tag" => verify_tag(rest),
        Some((command, rest)) if command == "release" => release(rest),
        _ => anyhow::bail!(USAGE),
    }
}

#[cfg(feature = "release")]
fn sign_manifest(args: &[String]) -> anyhow::Result<()> {
    release::sign_command(args)
}

#[cfg(feature = "release")]
fn verify_manifest(args: &[String]) -> anyhow::Result<()> {
    release::verify_command(args)
}

#[cfg(feature = "release")]
fn verify_tag(args: &[String]) -> anyhow::Result<()> {
    release::tag_command(args)
}

#[cfg(feature = "release")]
fn release(args: &[String]) -> anyhow::Result<()> {
    release::publish::command(args)
}

#[cfg(not(feature = "release"))]
fn sign_manifest(_: &[String]) -> anyhow::Result<()> {
    anyhow::bail!(
        "sign-manifest needs --features release: cargo run --locked -p xtask --features release -- sign-manifest ..."
    )
}

#[cfg(not(feature = "release"))]
fn verify_manifest(_: &[String]) -> anyhow::Result<()> {
    anyhow::bail!(
        "verify-manifest needs --features release: cargo run --locked -p xtask --features release -- verify-manifest ..."
    )
}

#[cfg(not(feature = "release"))]
fn verify_tag(_: &[String]) -> anyhow::Result<()> {
    anyhow::bail!(
        "verify-tag needs --features release: cargo run --locked -p xtask --features release -- verify-tag ..."
    )
}

#[cfg(not(feature = "release"))]
fn release(_: &[String]) -> anyhow::Result<()> {
    anyhow::bail!(
        "release needs --features release: cargo run --locked -p xtask --features release -- release ..."
    )
}
