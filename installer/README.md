# Installer

- `nsis/`: electron-builder 26.15.3's NSIS templates, frozen copies of `oracle/takeover/nsis/templates/`. They are never edited; an xtask test fails when they differ from the oracle. `include/StdUtils.nsh` is fetched at build time.
- `installer.nsh`: the Electron app's `build/installer.nsh`, unchanged, then two additions: `customCheckAppRunning`, which finds the app without WMI, and `preInit`, which takes the installer out of the folder it was started in, so that the old uninstaller can remove that folder at a takeover.
- `tools.json`: the NSIS bundles and the npm package the build downloads, each pinned by its digest. The build refuses the list unless it is exactly the bundles `oracle/takeover/nsis/plugins.json` names and the one package that gives `StdUtils.nsh`, each under a plain name of its own.
- `notices/`: the licences of what is compiled into the app but is not a crate (Lucide's icons); `cargo xtask notices` adds each file after the crates.

The installer is built and run on GitHub's runners only: `cargo xtask installer` refuses anywhere else. It writes `target\installer\out\OneLaunch-<version>-setup.exe` and `latest.yml`, and its last line in the log is `Built installer: OneLaunch-<version>-setup.exe, <size> bytes, SHA-512 <base64> ...`. Two workflows build it: `installer`, on a pull request, which keeps nothing; and `release`, on a version tag, which attaches the installer and its unsigned `latest.yml` to its run.

## Making a release

The owner's steps, on the owner's PC; agents never run any of them. Nothing reaches a user before the last step: a tag only starts a build, and a draft is not public.

The key file and its passphrase never leave the owner's hands: `openssl` (3.0 or newer) opens the key and asks for the passphrase itself. No secret is stored on GitHub either: the `release` workflow only reads, and it creates no release. A published release is never signed again; a fix is a new version.

The SHA-512 the signing tool takes comes from the log of the `release` run (the step that ran `cargo xtask installer`), never from the downloaded files, a release page or `latest.yml`. The installer and `latest.yml` travel side by side, and whoever can replace one can replace both so that they agree with each other; the run's log is written by the build itself. The tool signs only an installer that hashes to the value the log printed.

`--openssl` is the full path of an `openssl.exe` (for example `C:\Program Files\Git\usr\bin\openssl.exe` in a recent Git for Windows). A bare `openssl` is refused: Windows would look for it in the tool's own folder before PATH, and that program is handed the key file and asks for the passphrase. The tool prints the path and the version that program reports before the passphrase is asked; check both.

The release is made in `rjf2016/one-launch`: that repository's releases are the feed every installed copy asks, so each `gh release` command below names it. Without `--repo` a command run in this checkout acts on this repository's releases, which no copy reads.

Publish it as a full release, never as a pre-release: the installed copies, Electron and Rust alike, ask GitHub for the latest release, and GitHub never names a pre-release there. A release marked as a pre-release reaches nobody.

1. Tag the commit of `main` to release with `v` and the version of `crates/ol-app`, and push the tag: `git tag v<version> <commit>`, then `git push origin v<version>`. Only the owner can create a tag here. The `release` workflow starts. It refuses a tag that is not on `main`, that is not `v<version>`, or whose version is not above the latest published release (`cargo xtask verify-tag`); then it builds the installer, runs the five checks of `installer/tests` on that file, and attaches `OneLaunch-<version>-setup.exe` and the unsigned `latest.yml` to the run under the name `OneLaunch-v<version>`, for three days. A run that fails attaches nothing. Nothing was published, so delete the tag (`git push origin :refs/tags/v<version>`, then `git tag -d v<version>`), fix `main` and tag again.
2. Open the run on GitHub, find the line `Built installer: OneLaunch-<version>-setup.exe, ...` in the log of the step that ran `cargo xtask installer`, and copy the SHA-512 it gives.
3. `gh run download <run id> --repo rjf2016/one-launch-rs --name OneLaunch-v<version> --dir <folder>` (the id is the number in the run's address; `gh run list --repo rjf2016/one-launch-rs --workflow release` lists it too).
4. `cargo run --locked -p xtask --features release -- sign-manifest --installer <folder>\OneLaunch-<version>-setup.exe --manifest <folder>\latest.yml --built-sha512 <the SHA-512 from step 2> --key <primary key file> --openssl <full path of openssl.exe>`
5. In `<folder>`, rename `latest.signed.yml` to `latest.yml` over the unsigned one. Then make the draft, which this way never holds an unsigned manifest: `gh release create v<version> --repo rjf2016/one-launch --draft --title "One Launch <version>" --notes-file <notes file> <folder>\OneLaunch-<version>-setup.exe <folder>\latest.yml`. The notes are the owner's; the Electron releases carried the version's What's New entry.
6. `gh release download v<version> --repo rjf2016/one-launch --pattern "OneLaunch-*-setup.exe" --pattern latest.yml --dir <empty folder>`, then `cargo run --locked -p xtask --features release -- verify-manifest --installer <empty folder>\OneLaunch-<version>-setup.exe --manifest <empty folder>\latest.yml`; it must print `ok: <version> signed by <key id>`.
7. Publish the draft: `gh release edit v<version> --repo rjf2016/one-launch --draft=false --prerelease=false --latest`. Publishing creates the tag `v<version>` in `rjf2016/one-launch`, and that repository's own `Release` workflow reacts to every `v*` tag: it stops at its first check, because the tag is not the version in its `package.json`. Disabling that workflow there spares the failed run.
