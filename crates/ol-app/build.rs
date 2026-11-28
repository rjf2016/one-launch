#![forbid(unsafe_code)]

include!("src/latch.rs");

const ICON: &str = "../../oracle/assets/icons/app.ico";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/latch.rs");
    println!("cargo::rerun-if-changed={ICON}");
    for (name, _) in INSTALLED_BUILD_SWITCHES {
        println!("cargo::rerun-if-env-changed={name}");
    }
    let answer = generated_file(
        installed_build(switch),
        switch("CARGO_FEATURE_FAKE").is_some(),
    )
    .unwrap_or_else(|refused| panic!("{refused}"));
    let out = std::path::PathBuf::from(switch("OUT_DIR").expect("cargo names OUT_DIR"));
    std::fs::write(out.join(GENERATED), answer).expect("the build folder takes the latch's answer");
    let file_version = concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ".",
        env!("CARGO_PKG_VERSION_MINOR"),
        ".",
        env!("CARGO_PKG_VERSION_PATCH"),
        ".0"
    );
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(ICON)
        .set("ProductName", "One Launch")
        .set("FileDescription", "One Launch")
        .set("FileVersion", file_version)
        .set("CompanyName", "rjf2016")
        .set("LegalCopyright", "Copyright © 2026 rjf2016")
        .set("InternalName", "OneLaunch")
        .set("OriginalFilename", "OneLaunch");
    resource
        .compile()
        .expect("the resource compiler of the Windows SDK embeds the icon");
}

#[allow(
    clippy::disallowed_methods,
    reason = "a build script is told by its environment how to build"
)]
fn switch(name: &str) -> Option<String> {
    std::env::var(name).ok()
}
