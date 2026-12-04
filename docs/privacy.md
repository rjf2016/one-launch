# What leaves the PC

One Launch keeps the user's accounts, sign-ins and settings on this PC. It asks the internet for game artwork and for its own updates, and nothing else. This file says what each request carries, what never leaves, and how the app looks at processes and writes launcher-owned state, for every launcher. Riot's own rules are in [launchers/riot.md](launchers/riot.md); what is accepted as it is stands in [known-gaps.md](known-gaps.md#security).

## Who can send

- `ol-net` is the only crate that talks to a network, and the only one that takes `ureq`. It has two clients: `HttpsClient` for the internet (`crates/ol-net/src/lib.rs`) and `RiotLoopback`, which reaches `127.0.0.1` alone (`crates/ol-net/src/riot.rs`).
- `HttpsClient` is handed to the artwork lookups only when the run reaches real launchers: the installed build, or a build made on a PC started with `--real-launchers` (`Net::for_run`, `hand_net` in `crates/ol-app/src/main.rs`). The updater gets it only in the installed build (`real_updates`, same file). Any other run, fake launchers, captures and probes included, reaches nothing.
- Every request is https on the default port, follows no redirect by itself, asks no proxy from the environment, keeps no cookie, and sends only the headers the request names (`config` in `crates/ol-net/src/lib.rs`).
- A request is built only for the hosts and addresses below; any other cannot be made, because the request types refuse it (`crates/ol-platform-api/src/http.rs`, `crates/ol-platform-api/src/update_http.rs`).

## What leaves

| Data | To | When | Sent from |
| --- | --- | --- | --- |
| A game's display name, with `®`, `™` and `©` removed, URL-encoded | `store.steampowered.com/api/storesearch/`, then `steamcommunity.com/actions/SearchApps/` | Looking up the Steam id of a game that is not Steam's and has no known id | `Asking::steam_app_id`, `crates/ol-services/src/artwork/fetch.rs` |
| A Steam app id | `cdn.cloudflare.steamstatic.com`, then `shared.cloudflare.steamstatic.com`, which redirects to `shared.steamstatic.com` | Downloading a missing cover, hero or logo | `Asking::steam_picture`, same file |
| A Steam app id | `api.steampowered.com`, at the one address `HttpRequest::steam_store_items` builds; then `shared.steamstatic.com` for the file it names | Once, when both image servers have no cover (a 404 or Steam's gray placeholder) | `Asking::ask_steam_store`, same file; `HttpRequest::steam_store_items`, `crates/ol-platform-api/src/http.rs` |
| A Steam app id, or SteamGridDB's own game id | `www.steamgriddb.com/api/v2` (`grids`, `heroes`, `logos`, by `steam/<id>` or `game/<id>`) | For the kinds still missing, only when a key is stored | `Asking::steamgriddb`, `crates/ol-services/src/artwork/fetch.rs` |
| A game's display name, URL-encoded | `www.steamgriddb.com/api/v2/search/autocomplete/` | Only when no Steam id is known, and only with a key | `Asking::steamgriddb`, same file |
| The SteamGridDB API key | The SteamGridDB API only, in the `authorization: Bearer` header; never on an image download, never after a redirect | Each SteamGridDB API call | `HttpRequest::with_key`, `crates/ol-platform-api/src/http.rs`; `Asking::api`, `crates/ol-services/src/artwork/fetch.rs` |
| Nothing but the address SteamGridDB's answer names | `cdn2.steamgriddb.com` | Downloading a SteamGridDB picture | `Asking::download`, same file |
| Nothing of the user or the install: three fixed headers, the same for every copy | `github.com/rjf2016/one-launch` (`releases/latest`, then `latest.yml` and the installer under `releases/download/<tag>/`); for the two files, a redirect to a host under `githubusercontent.com` | Update checks and the download of a newer release, in the installed build only | `UpdateRequest`, `crates/ol-platform-api/src/update_http.rs`; `crates/ol-services/src/updates/check.rs`, `crates/ol-services/src/updates/download.rs` |
| The Riot product id and patchline, with the lockfile's per-run password as HTTP basic auth | `127.0.0.1` only, the Riot Client's own local server | Riot's "press Play", when the setting `riot.pressPlay` is on (the default) | `RiotLoopback::launch`, `crates/ol-net/src/riot.rs` |
| `steam://`, `com.epicgames.launcher://` and `battlenet://` links, and the page `https://www.steamgriddb.com/profile/preferences/api` | The Windows shell (whatever handler is registered) | Game launches; "Get a key" in Settings › Artwork | `WindowsShell`, `crates/ol-platform-win/src/shell.rs`; `WebPage`, `crates/ol-platform-api/src/ports.rs` |

- Every artwork request is a GET without a body, with four fixed headers beside Host (`FIXED_HEADERS`) and the key header for the SteamGridDB API alone.
- A picture is asked without the key. Redirects are followed by hand, three at most, only among the image hosts, within one 15 s limit for the whole chain (`Asking::download`).
- The key is read from the vault at the moment a lookup needs it, and never cached. An error SteamGridDB sends back is kept with any repeat of the key removed.
- The updater follows at most five redirects in a row (`MOST_REDIRECTS`, `crates/ol-services/src/updates/redirects.rs`), and only where `UpdateRequest::redirected` allows.
- The Riot request is the only thing the app sends to anything of Riot's. Its rules are rule 4 of [launchers/riot.md](launchers/riot.md).

## What never leaves

None of these is sent anywhere, in any request, header or address:

- account logins, display names and passwords;
- session blobs (a launcher's sign-in);
- launcher account ids, SteamID64s and Riot IDs;
- the data folder's path and the Windows user name;
- any per-install identifier: none is made, and the update requests carry the fixed headers alone;
- any log line;
- any telemetry or crash report: no such code exists.

A Riot session is never exported anywhere ([launchers/riot.md](launchers/riot.md), rule 9).

Handing a password or a link to a program on this PC is not sending it: what that leaves open is in [known-gaps.md](known-gaps.md#security).

## Processes and launcher-owned state

These rules hold for every launcher. Riot adds its own in [launchers/riot.md](launchers/riot.md).

### Looking at processes

The process port is `WindowsProcesses`, in `crates/ol-platform-win/src/processes.rs` and `crates/ol-platform-win/src/processes/win32.rs`.

1. **No `tasklist`, `taskkill`, `Get-Process -Path` (or its `Path`), or WMI** (`Get-WmiObject`, `Get-CimInstance`, `ExecutablePath`). They make the WMI host, or PowerShell, ask every process for memory-read access, which anti-cheat drivers watch. No PowerShell, `cmd.exe` or `reg.exe` runs for the processes or the registry. The table is read from the kernel with `NtQuerySystemInformation(SystemProcessInformation)`, which opens no process.
2. **Running image names** come from that table, names only; one read answers a set of names (`running_names`).
3. **An empty or failed listing is an error, never "nothing runs"**: a switch would otherwise write under a running launcher. A table that does not parse, or does not name this very process (its name, start time and session), is an error. The adapters pass that error on.
4. **Paths** (preflight only) come from the kernel's table of ids and images (`SystemProcessIdInformation`), which opens no process. `QueryDosDevice` maps `\Device\...` to drive letters, and `\Device\Mup\` to a share. The table is read again before and after, and a path whose process changed is dropped.
5. **Close** posts `WM_CLOSE` to the first visible window without an owner of each process of the image (the one `taskkill /IM` would pick), or to every hidden window without an owner when none is visible. It does not wait. A post refused with access denied, when none got through, is `PROCESS_ACCESS_DENIED`. A process with no window gets nothing, and a kill follows.
6. **Kill** ends the image's processes with what they started, unless the caller asks for the image alone (`tree: false`, as the Battle.net and Riot kills do). A child counts only when its parent is older than it, because Windows reuses ids. Never One Launch itself or any process it descends from. Each target is opened with `PROCESS_TERMINATE | PROCESS_SYNCHRONIZE` (and `PROCESS_QUERY_LIMITED_INFORMATION` to read its start time), checked to be the same process (id and start time unchanged), then ended with `TerminateProcess(1)`. A process already gone is not a failure. Only processes with the image name count as denied or failed: `PROCESS_ACCESS_DENIED` when denied, "Could not end <image> (Windows error <code>)" when failed.
7. **Close and kill** act only in this app's own Windows session, and refuse while the image also runs under another user.
8. **Start** runs a program by its full path, detached, and returns once the process exists; a failure reads "Could not start <image> (Windows error <code>)".
9. **Image names** are fixed in the code. For a close or a kill the port refuses a blank name, one longer than 260 bytes, one holding `\`, `/`, `:` or a NUL, and a protected one. No other shape is checked, because no shell or other program sees a name: the port only compares it with the names in the kernel's table.
10. **A close or a kill never passes for done** on an answer the app did not understand.
11. **Error text never holds a command line.** It is fixed words and the Windows error code. A password argument (`ProcessArg::Secret`) is never printed.
12. **Access denied** reads, word for word: "Windows would not let One Launch close <image>. It is most likely running as administrator: close it yourself, or start One Launch as administrator too, then try again." (`ProcessError::AccessDenied`, `crates/ol-platform-api/src/ports.rs`).
13. The adapters only ever pass image names. Close, kill and start never choose a Riot game, Vanguard, or anything they started (`PROTECTED_IMAGES`, `crates/ol-platform-api/src/protected.rs`); see [launchers/riot.md](launchers/riot.md), rule 1.

### Writing to the registry and to launcher files

The registry port is `WindowsRegistry`, in `crates/ol-platform-win/src/registry.rs`.

1. **Hives**: `HKCU` and `HKLM` only. Writes go under `HKCU` alone; a write under `HKLM` is refused.
2. **Launcher-owned registry values are written only inside a switch and a backup restore**: `run_switch`, its rollback included, and `restore_backup`, through the write functions in `crates/ol-services/src/switch.rs`. The same holds for launcher-owned files. No other code calls a writer port (`RegistryWriter`, `FileWriter`) on launcher-owned state. The only other registry writes are to One Launch's own entry for Start with Windows: it sets or removes the Run value `OneLaunch` and removes Task Manager's mark for it ([known-gaps.md](known-gaps.md#installed-copy)).
3. **No program runs for the registry**: no `reg.exe`, `cmd.exe` or PowerShell, so the data never meets a shell and no program is looked up on `PATH`. The port calls the Windows registry API, in the 64-bit view.
4. **Refused characters**: a key name, a value name or text data that holds a NUL is refused, because a name or a text is read only up to its first NUL. Binary data must be given as hex pairs, and a DWORD is 32 bits by its type. No other shape is checked, because no shell sees the names or the data (rule 3); text data may hold a double quote, as One Launch's own Run value for Start with Windows does.
5. **Reads**: a key or value that is not there reads as absent. Any other failure is an error, never "absent", except in four reads that only name or list games, from which no launcher-owned value or file is written:
   - the search for Battle.net's installed games passes over a key under the Uninstall key that it cannot open or read, and a product key whose values it cannot list: that game is missing from the Library;
   - Riot's read of a game's display name from its uninstall entry: when it fails, the game is named from One Launch's own product table;
   - the look for a running Riot game: when detecting the client fails, as a failed registry read makes it, the game is named from that table; it is still found by its image name, and the switch, the restore or the launch is still refused;
   - Epic's health check: when it cannot read `AppDataPath` again for its message, the message names no manifests folder.
6. **Write failures** name what failed and the Windows error code, never the data. Deleting a value that is not there is a success.
