# Riot Client rules

The Riot Client signs in from one plain-text file, `RiotGamesPrivateSettings.yaml`. The switch is Epic's shape: store each account's copy of that file, put it back while the client is closed, restart the client, confirm the sign-in from the log and the account id the file names. A game is handed to the client the way its own shortcut does it; on build 140 that opens the game's page and waits for the user's Play, because Riot turned auto-launch off. Riot's anti-cheat (Vanguard) and account enforcement are strict and Riot approves no third-party tool, so the goal is to look, to Riot, exactly like the user restarting the genuine client on their own PC.

## Rules

These are not traded for convenience.

1. **Game processes and Vanguard are off limits.** No handle, path query, signal, or kill for a Riot game or for `vgc`, `vgk`, `vgtray`. `isRunning`, `runningGame` and the launch confirmation use image names only, from a listing that opens no process: not `tasklist`, which makes Windows ask every process for memory-read access. A forced kill of the client passes `tree: false`: the game is the client's child. The platform's `isRunning`, `listProcesses()`, close, and kill work this way for every launcher.
   - In this codebase: `isRunning` is `RiotAdapter::is_running` and `runningGame` is `RiotAdapter::find_running_game` (`crates/ol-adapters/src/riot/mod.rs`); the platform's `isRunning`, `listProcesses()`, close and kill are `is_running`, `list_processes`, `close` and `kill` of the process port (`crates/ol-platform-api/src/ports.rs`), done by `WindowsProcesses` (`crates/ol-platform-win/src/processes.rs`).
2. **No switch while a Riot game runs.** Refuse and ask the user to close the game. There is no "close it for me": closing the client mid-match is a leave, with queue penalties.
3. **No memory access, injection, hooks, overlays, drivers, or elevation.**
4. **No traffic to Riot's servers.** Never call them; an expired session hands over to a manual sign-in and is never refreshed in the background. The client's local server is used for one thing: the launch request its own Play button sends (`POST /product-launcher/v1/products/<product>/patchlines/<patchline>`), from `launchGame` alone, after the client has opened the game's page, to `127.0.0.1` on the port in `Config\lockfile`. The lockfile is read for that call and nothing else; its per-run password is used once and never stored or logged. No other endpoint.
   - In this codebase: `launchGame` is `RiotAdapter::launch_game` (`crates/ol-adapters/src/riot/mod.rs`), which sends the request through `RiotLoopback::launch` (`crates/ol-net/src/riot.rs`).
5. **No credential automation.** Never pass, type, or paste a password into the client. Copy to clipboard for the user stays.
6. **One launcher file is written:** `RiotGamesPrivateSettings.yaml`, while the client is closed, after a snapshot, only in `runSwitch` and `applyRestore`. Never the install folders, `%ProgramData%\Riot Games`, `machine.cfg`, `RiotClientSettings.yaml`, or anything of Vanguard's.
   - In this codebase: `runSwitch` and `applyRestore` are `run_switch` and `restore_backup` (`crates/ol-services/src/switch/riot.rs`), which write the file only through `write_riot_session` (`crates/ol-services/src/switch.rs`).
7. **Keep the device identity.** `rso-authenticator.tdid` is Riot's "remember this device" marker. Never delete the file or the data folder, and never create the file (the client writes it at its first start). The signed-out state is the client's own: `psl.authorization.riot-client: null`, nothing else touched. Tools that wipe the device marker get an email verification on every switch.
8. **Never present an old token.** The client swaps the refresh token for a new one at every start and rewrites the file within seconds, so a stored copy is out of date as soon as the client has started from it. Before every overwrite of the file, a rollback included, store the session on disk for the account it belongs to. Write only the newest stored copy.
9. **Sessions never leave the PC.** No export or import of Riot sessions.
10. **Start the client the way its own shortcut does:** `RiotClientServices.exe` with no arguments for a plain switch, with `--launch-product` and `--launch-patchline` for a game: at the start of a switch that a launch follows, or handed to the running client. The arguments count only at the client's start.
11. The file is a bearer credential: vault-encrypted in `launcher_sessions` and in backups (`sensitive: true`), decrypted only at the moment of the write, never logged. Plans and UI show a fingerprint.
   - In this codebase: `sensitive: true` is `BackupFile::sensitive`, set for the file in `crates/ol-services/src/switch/riot.rs`; such a copy is stored as `<relative>.enc` (`crates/ol-services/src/backup.rs`).
12. No notice or opt-in copy, and no claim of Riot's approval.

## Processes, the switch and the launch

- **`tasklist` and `taskkill /IM` are not quiet.** Both list processes through WMI (`SELECT ... FROM Win32_Process`, no path or command line), and for each run the WMI host (`WmiPrvSE.exe`, not the caller) opens every running process asking for `PROCESS_QUERY_INFORMATION | PROCESS_VM_READ` (traced: 235 of 235 processes, twice). A Riot game and Vanguard get that request whenever anything on the PC runs `tasklist`, so it is ordinary, but the adapter must not be the cause: no `tasklist`, `taskkill`, WMI, or `Get-Process` path for anything Riot. One Launch runs none of them: `WindowsProcessController` lists, closes, and kills without WMI.
  - In this codebase: `WindowsProcessController` is `WindowsProcesses` (`crates/ol-platform-win/src/processes.rs`), which reads the process table with `NtQuerySystemInformation` (`crates/ol-platform-win/src/processes/win32.rs`).
- **A running Riot game refuses the switch and the restore** with `GAME_RUNNING` (`GameRunningError`, a refusal code: the user closes the game, there is no "close it for me"). The dry-run plan carries the same sentence as a warning. The check is `findRunningGame()`, image names only, and a process listing that fails refuses as well: only the status's `runningGame()` reads a failed listing as no game.
  - In this codebase: `GameRunningError` is `AdapterError::GameRunning` (`crates/ol-adapters/src/error.rs`) and `findRunningGame()` is `RiotAdapter::find_running_game` (`crates/ol-adapters/src/riot/mod.rs`); the Riot adapter has no status `runningGame()`, and every caller passes a failed listing on as an error.
- The file is never created: without it the plan is not executable and the user starts the client once by hand (rule 7).
- `restoreBackup` refuses while the client runs (`LAUNCHER_RUNNING`; the user exits it from the tray icon) and while a game runs, and takes a "Before restoring" snapshot first (pinned when the state it replaces is a sign-in nobody owns).
  - In this codebase: `restoreBackup` is `restore_backup` (`crates/ol-services/src/switch/riot.rs`).
- Refused before anything is touched, with refusal codes (WARN), so the job fails with the switch kept ("only the game launch failed"): a Riot game running (`GAME_RUNNING`: "<game> is already running." for the same product, "<game> is running. Close it, then press Play again: One Launch never closes a Riot game." for another), and a product the newest run log reports out of date (`GAME_NOT_PLAYABLE`: "<game> needs an update before it can start. Update it in the Riot Client window, then press Play again."). The launch dialog's picker says the same before the switch ("The Riot Client wants to update <game> first…"). The switch's own start still carries the game's arguments then, as the game's shortcut would, so the client opens on the game's page with its update waiting. A process listing that fails refuses as well, with its own error rather than a refusal code: the game check never fails open (`findRunningGame`).
  - In this codebase: this is the start of `RiotAdapter::launch_game`, and `findRunningGame` is `RiotAdapter::find_running_game` (`crates/ol-adapters/src/riot/mod.rs`).

## What Riot acts on

- Vanguard blocks tools that read game memory and has no allow list. Riot's third-party policy targets tools that affect game integrity or give an advantage; it does not mention account switchers.
- The Terms of Service forbid "unauthorized third party programs, including ... automation programs that interact with the Riot Services in any way". Broad enough to cover a switcher if Riot chose to; only an answer from Riot removes that.
- Alternate accounts are allowed when the player created and levelled them and never shares them. Shared, bought, and boosted accounts are suspended or banned, and a penalty on one account applies to every account Riot links to the same person. Riot support ships on by default with no notice; copy never claims Riot approval.

## Inspecting Riot files safely

- Print the session file as key structure with every value replaced by its length. Never extract, compare, or hash a value outside the adapter.
- When sampling a log: drop lines containing `telemetry`, `token`, or `cookies`, cut any JSON payload, and mask ids, emails, Riot IDs, and long runs before printing.
- Fixtures: placeholders of the same shape and length for every cookie, token, and id; telemetry lines removed.
