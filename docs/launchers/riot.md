# Riot Client rules

The Riot Client signs in from one plain-text file, `RiotGamesPrivateSettings.yaml`. The switch is Epic's shape: store each account's copy of that file, put it back while the client is closed, restart the client, confirm the sign-in from the log and the account id the file names. A game is handed to the client the way its own shortcut does it; on build 140 that opens the game's page and waits for the user's Play, because Riot turned auto-launch off. Riot's anti-cheat (Vanguard) and account enforcement are strict and Riot approves no third-party tool, so the goal is to look, to Riot, exactly like the user restarting the genuine client on their own PC.

## Rules

These are not traded for convenience.

1. **Game processes and Vanguard are off limits.** No handle, path query, signal, or kill for a Riot game or for `vgc`, `vgk`, `vgtray`. `isRunning`, `runningGame` and the launch confirmation use image names only, from a listing that opens no process: not `tasklist`, which makes Windows ask every process for memory-read access. A forced kill of the client passes `tree: false`: the game is the client's child. The platform's `isRunning`, `listProcesses()`, close, and kill work this way for every launcher.
2. **No switch while a Riot game runs.** Refuse and ask the user to close the game. There is no "close it for me": closing the client mid-match is a leave, with queue penalties.
3. **No memory access, injection, hooks, overlays, drivers, or elevation.**
4. **No traffic to Riot's servers.** Never call them; an expired session hands over to a manual sign-in and is never refreshed in the background. The client's local server is used for one thing: the launch request its own Play button sends (`POST /product-launcher/v1/products/<product>/patchlines/<patchline>`), from `launchGame` alone, after the client has opened the game's page, to `127.0.0.1` on the port in `Config\lockfile`. The lockfile is read for that call and nothing else; its per-run password is used once and never stored or logged. No other endpoint.
5. **No credential automation.** Never pass, type, or paste a password into the client. Copy to clipboard for the user stays.
6. **One launcher file is written:** `RiotGamesPrivateSettings.yaml`, while the client is closed, after a snapshot, only in `runSwitch` and `applyRestore`. Never the install folders, `%ProgramData%\Riot Games`, `machine.cfg`, `RiotClientSettings.yaml`, or anything of Vanguard's.
7. **Keep the device identity.** `rso-authenticator.tdid` is Riot's "remember this device" marker. Never delete the file or the data folder, and never create the file (the client writes it at its first start). The signed-out state is the client's own: `psl.authorization.riot-client: null`, nothing else touched. Tools that wipe the device marker get an email verification on every switch.
8. **Never present an old token.** The client swaps the refresh token for a new one at every start and rewrites the file within seconds, so a stored copy is out of date as soon as the client has started from it. Before every overwrite of the file, a rollback included, store the session on disk for the account it belongs to. Write only the newest stored copy.
9. **Sessions never leave the PC.** No export or import of Riot sessions.
10. **Start the client the way its own shortcut does:** `RiotClientServices.exe` with no arguments for a plain switch, with `--launch-product` and `--launch-patchline` for a game: at the start of a switch that a launch follows, or handed to the running client. The arguments count only at the client's start.
11. The file is a bearer credential: vault-encrypted in `launcher_sessions` and in backups (`sensitive: true`), decrypted only at the moment of the write, never logged. Plans and UI show a fingerprint.
12. No notice or opt-in copy, and no claim of Riot's approval.

## What Riot acts on

- Vanguard blocks tools that read game memory and has no allow list. Riot's third-party policy targets tools that affect game integrity or give an advantage; it does not mention account switchers.
- The Terms of Service forbid "unauthorized third party programs, including ... automation programs that interact with the Riot Services in any way". Broad enough to cover a switcher if Riot chose to; only an answer from Riot removes that.
- Alternate accounts are allowed when the player created and levelled them and never shares them. Shared, bought, and boosted accounts are suspended or banned, and a penalty on one account applies to every account Riot links to the same person. Riot support ships on by default with no notice; copy never claims Riot approval.

## Inspecting Riot files safely

- Print the session file as key structure with every value replaced by its length. Never extract, compare, or hash a value outside the adapter.
- When sampling a log: drop lines containing `telemetry`, `token`, or `cookies`, cut any JSON payload, and mask ids, emails, Riot IDs, and long runs before printing.
- Fixtures: placeholders of the same shape and length for every cookie, token, and id; telemetry lines removed.
