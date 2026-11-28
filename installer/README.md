# Installer

- `nsis/`: electron-builder 26.15.3's NSIS templates, frozen copies of `oracle/takeover/nsis/templates/`. They are never edited; an xtask test fails when they differ from the oracle. `include/StdUtils.nsh` is fetched at build time.
- `installer.nsh`: the Electron app's `build/installer.nsh`, unchanged, then two additions: `customCheckAppRunning`, which finds the app without WMI, and `preInit`, which takes the installer out of the folder it was started in, so that the old uninstaller can remove that folder at a takeover.
- `tools.json`: the NSIS bundles and the npm package the build downloads, each pinned by its digest. The build refuses the list unless it is exactly the bundles `oracle/takeover/nsis/plugins.json` names and the one package that gives `StdUtils.nsh`, each under a plain name of its own.
- `notices/`: the licences of what is compiled into the app but is not a crate (Lucide's icons); `cargo xtask notices` adds each file after the crates.

The installer is built and run on GitHub's runners only: `cargo xtask installer` refuses anywhere else. It writes `target\installer\out\OneLaunch-<version>-setup.exe` and `latest.yml`, and its last line in the log is `Built installer: OneLaunch-<version>-setup.exe, <size> bytes, SHA-512 <base64> ...`.

## Signing a release

The owner's step, on the owner's PC; agents never run any of it. The key file and its passphrase never leave the owner's hands: `openssl` (3.0 or newer) opens the key and asks for the passphrase itself. A published release is never signed again; a fix is a new version.

The SHA-512 the tool takes comes from the log of the build's run on GitHub (the step that ran `cargo xtask installer`), never from the release page or from `latest.yml`. The installer and `latest.yml` sit side by side in the draft release, and whoever can replace one there can replace both so that they agree with each other; the run's log is written by the build itself. The tool signs only an installer that hashes to the value the log printed.

`--openssl` is the full path of an `openssl.exe` (for example `C:\Program Files\Git\usr\bin\openssl.exe` in a recent Git for Windows). A bare `openssl` is refused: Windows would look for it in the tool's own folder before PATH, and that program is handed the key file and asks for the passphrase. The tool prints the path and the version that program reports before the passphrase is asked; check both.

The release is the one in `rjf2016/one-launch`: that repository's releases are the feed every installed copy asks, so each `gh` command below names it. Without `--repo` a command run in this checkout acts on this repository's releases, which no copy reads.

Publish it as a full release, never as a pre-release: the installed copies, Electron and Rust alike, ask GitHub for the latest release, and GitHub never names a pre-release there. A release marked as a pre-release reaches nobody.

1. Open the build's run on GitHub, find the line `Built installer: OneLaunch-<version>-setup.exe, ...` in the log of the step that ran `cargo xtask installer`, and copy the SHA-512 it gives.
2. `gh release download <tag> --repo rjf2016/one-launch --pattern "OneLaunch-*-setup.exe" --pattern latest.yml --dir <folder>`
3. `cargo run --locked -p xtask --features release -- sign-manifest --installer <folder>\OneLaunch-<version>-setup.exe --manifest <folder>\latest.yml --built-sha512 <the SHA-512 from step 1> --key <primary key file> --openssl <full path of openssl.exe>`
4. In `<folder>`, rename `latest.signed.yml` to `latest.yml` over the unsigned one, then `gh release upload <tag> latest.yml --repo rjf2016/one-launch --clobber`.
5. `gh release download <tag> --repo rjf2016/one-launch --pattern "OneLaunch-*-setup.exe" --pattern latest.yml --dir <empty folder>`, then `cargo run --locked -p xtask --features release -- verify-manifest --installer <empty folder>\OneLaunch-<version>-setup.exe --manifest <empty folder>\latest.yml`; it must print `ok: <version> signed by <key id>`.
6. Publish the draft: `gh release edit <tag> --repo rjf2016/one-launch --draft=false --prerelease=false --latest`.
