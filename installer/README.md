# Installer

- `nsis/`: electron-builder 26.15.3's NSIS templates, frozen copies of `oracle/takeover/nsis/templates/`. They are never edited; an xtask test fails when they differ from the oracle. `include/StdUtils.nsh` is fetched at build time.
- `installer.nsh`: the Electron app's `build/installer.nsh`, unchanged, then `customCheckAppRunning`, which finds the app without WMI.
- `tools.json`: the NSIS bundles and the npm package the build downloads, each pinned by its digest.

The installer is built and run on GitHub's runners only: `cargo xtask installer` refuses anywhere else. It writes `target\installer\out\OneLaunch-<version>-setup.exe` and `latest.yml`.
