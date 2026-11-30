# One Launch

Launch any game, from any launcher, on any account. One Launch finds the games of Steam, Epic Games, Battle.net and Riot Games, keeps your accounts for each, and switches the launcher to the account you pick before it starts the game. Windows only. Built in Rust on GPUI.

Installing this version over the Electron version of One Launch (1.0.0-beta.2) takes it over in place: the data folder, accounts, saved sign-ins and settings carry over. See `docs/data-folder.md`.

## Building and running

- `cargo xtask check` runs everything a pull request must pass: `--tier 0` for formatting, the lints, the secret scan and `cargo deny`; `--tier 1` for clippy, build and tests of the crates without GPUI.
- The secret scan reads every tracked or new file, and its name. `xtask/secrets.allow` lists the exact placeholder values it lets through. `xtask/secrets.sealed` holds one sha256 per line, of a file's path with forward slashes, a zero byte and the file's bytes: a file under `testdata/` whose path and bytes hash to a line has made-up ids and profile paths, so it and its name are checked only for private keys, GitHub tokens and authorization headers. A new file, a copy or a move to another path, or a file whose bytes changed, is scanned in full, a line that matches no file under `testdata/` fails, and the list itself is scanned like any file.
- `cargo run --locked -p ol-app -- --data-dir=<scratch folder>` runs the app on a folder of its own. A build made on a PC refuses to start without `--data-dir`, and refuses the real data folder or a folder inside it.
- With `--features fake` the app runs on simulated launchers; see `docs/fake-launchers.md`.
- Every dependency comes from `[workspace.dependencies]` at an exact version; builds and tests take `--locked`.

## Docs

| File | What it covers |
| --- | --- |
| `docs/architecture.md` | The crates, the crate graph the checks hold, the platform ports, threads, approved and banned dependencies |
| `docs/data-folder.md` | The data folder, the database schema, the vault, the switch journal, launcher-file snapshots, logs |
| `docs/known-gaps.md` | Known limits and accepted behaviour; check here before reporting a bug |
| `docs/launchers/riot.md` | The rules for the Riot Client and Vanguard, which no change may break |
| `docs/launchers/steam.md`, `epic.md`, `battlenet.md` | What a switch and its restore read and write for that launcher, and what they never touch |
| `docs/privacy.md` | What leaves the PC and what never does; the rules for looking at processes and writing launcher-owned state, for every launcher |
| `docs/fake-launchers.md` | Running the app on simulated launchers; the scenario and `knobs.json` format |
| `docs/gpui.md` | The GPUI pin, its features, licences, and how to move it |
| `docs/installer-contract.md` | What the installer, uninstaller and updater guarantee, so an installed 1.0.0-beta.2 updates in place and an older build can replace this one; the ids the installer checks print |
| `docs/vault-format.md` | How the vault key and the sealed values sit on disk |

## Folders

| Path | What it is |
| --- | --- |
| `crates/` | The app, one crate per row of `docs/architecture.md`; `ol-app` builds `OneLaunch.exe` |
| `docs/` | Developer documentation |
| `assets/` | The icons and the What's New image the app and the installer build embed |
| `testdata/` | What the tests read: fixtures of the data folder and of the launchers' files, recorded cases, recorded runs on fake launchers, update recordings, the fake-launcher scenarios |
| `installer/` | The NSIS installer's sources, electron-builder's upstream copy they are checked against, its licence notices and the scripts that test it on GitHub's runners |
| `xtask/` | `cargo xtask`: the checks, the installer build, `latest.yml`, licence notices, the release tool |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `tools.toml` | The pins: every dependency at an exact version, the Rust toolchain, the cargo tools |
| `deny.toml`, `clippy.toml`, `rustfmt.toml` | Banned crates, accepted licences and sources; banned calls; formatting |
