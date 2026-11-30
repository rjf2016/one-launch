# Architecture

One Launch is a Cargo workspace. The app is `crates/ol-app`, which builds `OneLaunch.exe`. `xtask` holds the checks, the installer build and the release tool.

## Workspace

```
ol-model <- ol-formats
ol-model <- ol-platform-api <- ol-runtime
            ol-store, ol-vault <- ol-adapters <- ol-services <- ol-api
ol-api <- ol-ui (<- ol-ui-kit), ol-automation, ol-replay <- ol-app
implementations of ol-platform-api: ol-platform-win, ol-net (real) | ol-platform-fake, ol-sim (feature `fake`)
```

| Crate | Responsibility |
| --- | --- |
| `ol-model` | Plain types shared by every layer: accounts, games, launchers, settings, switch plans and jobs, health reports, error codes, the log's redaction of names |
| `ol-formats` | Byte-preserving readers and writers of the launchers' files: VDF, INI, the Battle.net config, the Riot YAML subset, Battle.net's product database, the launchers' logs, `latest.yml`, Windows paths (`winpath`). Pure functions |
| `ol-platform-api` | The ports the rest of the app reaches the PC through (see Platform ports), their plain types, and shared validation such as image-name and registry-path rules |
| `ol-runtime` | `wait_until`, `Aborted` and the timing overrides that waits read |
| `ol-store` | The SQLite database: open, pragmas, the migrations to version 5, copies of the database, the repositories |
| `ol-vault` | The vault: the os_crypt `v10` codec, reading and creating `Local State` with unknown keys kept, its health |
| `ol-adapters` | One adapter per launcher (Steam, Epic, Battle.net, Riot) and their shared helpers. Adapters read, plan and wait; they do not write |
| `ol-services` | Log, accounts, saved sign-ins, launcher-file backups, the switch journal, launchers, library, artwork, launch jobs, the switch pipeline, clipboard, updates, the data folder |
| `ol-api` | `Backend`, the composition root the UI talks to |
| `ol-platform-win` | The only crate with `unsafe` and the `windows` dependency: registry, processes, files, shell, clipboard, DPAPI, tray, window, single instance, login item |
| `ol-net` | The app's one way to the internet: the HTTPS client on ureq for the artwork and update requests, with no redirect, proxy or cookie, and the Riot Client loopback request on an agent that reaches 127.0.0.1 alone |
| `ol-platform-fake`, `ol-sim` | In-process fakes of every port, and simulated launchers driven by a scenario and its knobs (see `fake-launchers.md`) |
| `ol-testkit`, `ol-replay` | Test helpers: vector loader, scratch folders, JSON normalisers; the headless replay of recorded runs |
| `ol-testkit-macros` | An empty proc-macro crate re-exported by `ol-testkit` |
| `ol-ui-kit`, `ol-ui`, `ol-automation`, `ol-app` | The only crates that reach GPUI. `ol-ui-kit` holds the text field, text area and theme; `ol-ui` the screens; `ol-automation` is empty; `ol-app` builds `OneLaunch.exe` |
| `xtask`, `installer\` | `cargo xtask check`, the installer build, `latest.yml`, licence notices, the release tool |

Enforcement:

- `#![forbid(unsafe_code)]` is the first line of code in every crate root except `ol-platform-win`'s.
- The tier 1 checks (clippy, build, tests) run on the crates without GPUI.
- The crate graph below is checked by `cargo xtask check`.

### Crate graph

The diagram above gives the layers. This table is the record: `cargo xtask check` reads it and fails when a manifest and a row differ, when a crate outside the four GPUI crates reaches a `gpui` package through any dependency, or when a crate depends on a spike. "Depends on" is the crate's dependencies and build dependencies on other members, optional ones included; "In tests" is its dev-dependencies.

| Crate | Depends on | In tests |
| --- | --- | --- |
| `ol-model` | none | `ol-testkit` |
| `ol-formats` | `ol-model` | `ol-testkit` |
| `ol-platform-api` | `ol-model` | `ol-testkit` |
| `ol-runtime` | `ol-model`, `ol-platform-api` | `ol-testkit` |
| `ol-store` | `ol-model` | `ol-testkit` |
| `ol-vault` | `ol-model`, `ol-platform-api` | `ol-platform-win`, `ol-testkit` |
| `ol-adapters` | `ol-formats`, `ol-model`, `ol-platform-api`, `ol-runtime`, `ol-store`, `ol-vault` | `ol-platform-fake`, `ol-sim`, `ol-testkit` |
| `ol-services` | `ol-adapters`, `ol-formats`, `ol-model`, `ol-platform-api`, `ol-runtime`, `ol-store`, `ol-vault` | `ol-platform-fake`, `ol-sim`, `ol-testkit` |
| `ol-api` | `ol-adapters`, `ol-model`, `ol-platform-api`, `ol-runtime`, `ol-services`, `ol-store`, `ol-vault` | `ol-platform-fake`, `ol-sim`, `ol-testkit` |
| `ol-platform-win` | `ol-model`, `ol-platform-api` | `ol-testkit` |
| `ol-net` | `ol-formats`, `ol-model`, `ol-platform-api` | `ol-testkit` |
| `ol-platform-fake` | `ol-model`, `ol-platform-api` | `ol-testkit` |
| `ol-sim` | `ol-formats`, `ol-model`, `ol-platform-api`, `ol-platform-fake`, `ol-runtime` | `ol-testkit` |
| `ol-testkit-macros` | none | none |
| `ol-testkit` | `ol-testkit-macros` | none |
| `ol-replay` | `ol-api`, `ol-formats`, `ol-model`, `ol-platform-api`, `ol-platform-fake`, `ol-runtime`, `ol-sim`, `ol-testkit`, `ol-vault` | none |
| `ol-ui-kit` | none | `ol-testkit` |
| `ol-ui` | `ol-api`, `ol-model`, `ol-runtime`, `ol-ui-kit` | `ol-platform-fake`, `ol-sim`, `ol-testkit` |
| `ol-automation` | `ol-api`, `ol-model`, `ol-platform-fake`, `ol-ui-kit` | `ol-testkit` |
| `ol-app` | `ol-api`, `ol-automation`, `ol-model`, `ol-net`, `ol-platform-api`, `ol-platform-fake`, `ol-platform-win`, `ol-replay`, `ol-runtime`, `ol-sim`, `ol-ui`, `ol-ui-kit` | `ol-testkit` |
| `xtask` | `ol-formats`, `ol-services` | none |

In `ol-app`, `ol-automation` is behind the feature `automation`, and `ol-platform-fake`, `ol-sim` and `ol-replay` behind the feature `fake`. In `xtask`, `ol-formats` and `ol-services` are behind the feature `release`, which only the release signing step turns on: it reads and checks a release manifest with the app's own code.

## Platform ports

Everything that reaches the PC goes through a trait of `ol-platform-api`. `ol-platform-win` and `ol-net` implement them for real; `ol-platform-fake` and `ol-sim` implement them in process.

- `RegistryReader` and `RegistryWriter`.
- `ProcessLister` and `ProcessRunner`.
- `FileReader` and `FileWriter` (`write_atomic`). The fake behind them, `ScratchFiles`, is the real disk under the scenario folder and the data folder and refuses every other path, so a test cannot reach a real launcher's files.
- `Shell`, `Clipboard`, `DataProtector` (DPAPI, beneath the vault), `LoginItem`.
- `HttpClient`; `UpdateHttp`, the updater's requests; `InstallerStart`, which starts the downloaded installer at quit; `RiotLocalLaunch`, the launch request to the Riot Client's own loopback server.
- `Clock`, whose `sleep` takes a `CancelToken`.

Launcher-owned writes are the thirteen functions at the top of `crates/ol-services/src/switch.rs`, from `write_login_users` to `write_restored`, each through `FileWriter` or `RegistryWriter`. The four modules under `switch/` read, wait and decide, and call those functions to write. No adapter is handed a writer.

## Adapters and the switch

Each launcher's adapter is a struct of `ol-adapters` with plain blocking methods that return `Result<_, AdapterError>`. `Adapter` in `crates/ol-services/src/launchers.rs` is the enum of the four and hands each call to the launcher's own. The switch is `run_switch` in `crates/ol-services/src/switch.rs`, over `SwitchOptions` and a `SwitchSink`.

## Threads

There is no async executor. The adapters and the switch pipeline are plain blocking code over the ports.

- The database lives on a thread of its own. `Backend` is a handle that sends that thread a request and waits for the answer, so it can be cloned and held anywhere.
- A launch job runs on a thread of its own that never touches the database. It asks the database's thread for what a switch needs of the accounts and their saved sign-ins (`StoreThread`), waits for the answer, and hands its result to the backend.
- Every timed wait of an adapter or of the switch pipeline goes through `Clock::sleep` with a `CancelToken`. Waits of one thread for another are not timed and take no token. The backend joins the job's thread before it starts the next job, and at shutdown after it has stopped the job through its token.
- The fake clock moves time only when something sleeps, so tests on fake launchers are deterministic.

## UI

`ol-ui` holds the screens: the shell (title bar, sidebar), the Library, Accounts and an account's page, Settings, the launch dialog with its banner and the recovery dialog, the setup guide and What's New. It talks to `ol-api::Backend` directly and follows its change receivers (settings, artwork, updates, the running job) instead of polling.

From GPUI Kit only the unstyled layer is used (`gpui_kit::base`), for text input. `ol-ui-kit` wraps it as `TextField` and `TextArea` and holds the theme. Every other control is built in `ol-ui`.

## Dependencies

Every version in `[workspace.dependencies]` is exact, and every member takes its dependencies from there. A new dependency needs the maintainer's agreement.

Approved:

- UI: `gpui-pre` (as `gpui`), `gpui-pre-platform` (as `gpui_platform`), `gpui-kit` (default features off, `ol-ui-kit` only), `image`. See `gpui.md`.
- Storage and platform: `rusqlite` (bundled, backup), `windows` (`ol-platform-win` only).
- Serialisation: `serde`, `serde_json` with `preserve_order`.
- Crypto: `aes-gcm`, `sha2`, `base64`, `ed25519-dalek`, `getrandom`, `zeroize`.
- Utility: `uuid`, `time`, `semver`, `regex` (linear time), `thiserror`; `anyhow` in binaries only.
- Async: `futures-lite`, `async-channel`, `event-listener`, `async-task`, `async-trait`.
- Network: `ureq` with rustls.
- Build and tools: `winresource`, `cargo-deny`, `cargo-about`.

Banned (`deny.toml`):

- Process and registry: `sysinfo`, `heim`, `wmi`, any tasklist wrapper, `winreg`.
- Stack: `tokio`, `reqwest`, `openssl`, `native-tls`, `chrono`, `fancy-regex`.
- Generic parsers that would replace the byte-preserving ones: `serde_yaml`, `serde_yml`, `keyvalues-parser`, ini crates, `prost`.
- Wrappers the app implements itself: `arboard`, `clipboard-win`, `keyring`, DPAPI wrappers, single-instance and auto-launch crates, `rfd`.
- Updaters: `self_update`, `velopack`, the cargo-packager updater.
- Lineage: crates.io `gpui` and all git sources.

A ban covers our crates and everything they pull in. GPUI itself brings two banned crates, `chrono` and, in a build script, `winreg`; `deny.toml` allows each under the crates that bring it and nowhere else (see `gpui.md`).
