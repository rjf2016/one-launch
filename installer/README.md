# Installer

- `nsis/`: electron-builder 26.15.3's NSIS templates, frozen copies of `oracle/takeover/nsis/templates/`. They are never edited; an xtask test fails when they differ from the oracle. `include/StdUtils.nsh` is fetched at build time.
- `installer.nsh`: the Electron app's `build/installer.nsh`, unchanged, then `customCheckAppRunning`, which finds the app without WMI.
- `tools.json`: the NSIS bundles and the npm package the build downloads, each pinned by its digest.
- `notices/`: the licences of what is compiled into the app but is not a crate (Lucide's icons); `cargo xtask notices` adds each file after the crates.

The installer is built and run on GitHub's runners only: `cargo xtask installer` refuses anywhere else. It writes `target\installer\out\OneLaunch-<version>-setup.exe` and `latest.yml`.

## Signing a release

The owner's step, on the owner's PC; agents never run any of it. The key file and its passphrase never leave the owner's hands: `openssl` (3.0 or newer) opens the key and asks for the passphrase itself. A published release is never signed again; a fix is a new version.

1. `gh release download <tag> --pattern "OneLaunch-*-setup.exe" --pattern latest.yml --dir <folder>`
2. `cargo run --locked -p xtask --features release -- sign-manifest --installer <folder>\OneLaunch-<version>-setup.exe --manifest <folder>\latest.yml --key <primary key file> [--openssl <path to openssl.exe>]`
3. In `<folder>`, rename `latest.signed.yml` to `latest.yml` over the unsigned one, then `gh release upload <tag> latest.yml --clobber`.
4. `gh release download <tag> --pattern "OneLaunch-*-setup.exe" --pattern latest.yml --dir <empty folder>`, then `cargo run --locked -p xtask --features release -- verify-manifest --installer <empty folder>\OneLaunch-<version>-setup.exe --manifest <empty folder>\latest.yml`; it must print `ok: <version> signed by <key id>`.
5. Publish the draft: `gh release edit <tag> --draft=false`.
