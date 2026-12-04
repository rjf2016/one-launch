# Epic Games Launcher rules

The Epic Games Launcher keeps no list of accounts and no sign-in flag: it signs in from an opaque, Epic-encrypted value in `[RememberMe] Data` of `GameUserSettings.ini`. One Launch keeps one such saved sign-in per account. A switch puts it in place, restarts the launcher and confirms the sign-in from the launcher's own log. This page says what a switch and its restore read, what they write and what they never touch.

## Reads

`%LOCALAPPDATA%` and `%ProgramData%` are the folders Windows names for the current user.

| Value or file | What for | Limit | When it is missing |
| --- | --- | --- | --- |
| `InstallLocation` of Epic's entry under `HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall` (`UNINSTALL_KEY`), with `\Launcher` added | Detection, after the folder chosen in Settings | | The next place is tried |
| `HKLM\SOFTWARE\Classes\com.epicgames.launcher\shell\open\command`, default value | Detection: its first quoted program, four folders up | | The next place is tried, then `C:\Program Files (x86)\Epic Games\Launcher` |
| `HKLM\SOFTWARE\WOW6432Node\Epic Games\EpicGamesLauncher`, `AppDataPath` | The manifests folder, `<AppDataPath>\Manifests` | | `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests` |
| `<Manifests>\<id>.item` | Installed games | 4 MiB each | No games |
| `%ProgramData%\Epic\UnrealEngineLauncher\LauncherInstalled.dat` | The health check alone | 4 MiB | The health check warns |
| `%LOCALAPPDATA%\EpicGamesLauncher\Saved\Config\Windows\GameUserSettings.ini` and `...\Config\WindowsEditor\GameUserSettings.ini` | The remembered session and the accounts that signed in on this PC | 4 MiB | The plan cannot run; the account list is empty |
| `%LOCALAPPDATA%\EpicGamesLauncher\Saved\Logs\EpicGamesLauncher.log` | The sign-in outcome | The last 8 MiB | Empty |

- Which settings file: the files that exist, the newest first. Two written within 2 s of each other count as one write, and `WindowsEditor` wins. The newest is read; every one that exists is copied and written.
- A settings file that is not UTF-8 text is refused before anything is closed, written or saved: a UTF-16 file or one with a zero byte, and one with any other byte that is not UTF-8. Of two files, an older one that is not UTF-8 is left as it is.
- Epic keeps nothing of a sign-in in the registry, and the app writes nothing there for Epic.

## Writes

Only the switch (`run_switch` in `crates/ol-services/src/switch/epic.rs`), its rollback and `restore_backup` write, through `write_game_user_settings` and `restore_epic` in `crates/ol-services/src/switch.rs`. They write only while the launcher is closed, and only after a snapshot. A launcher that something else started meanwhile stops the switch.

| Target | Change | When |
| --- | --- | --- |
| Every `GameUserSettings.ini` that exists, in both folders | `[RememberMe]`: `Enable` set to `True`, and `Data` set to the saved sign-in, or removed when the switch signs the launcher out (no saved sign-in to use). `[Offline]`: `Data` set to the saved offline value, or removed when the saved sign-in has none or on a sign-out. `Enable=False` is never written | Only when the rewrite changes the file; a file whose rewrite changes nothing is left untouched |

How each file is written:

- A key that is there is replaced where it stands, and a second line of the same key is dropped. A key that is not there goes after the section's last entry, before its blank lines. A section that is not there is made at the end of the file. Removing a key deletes its lines.
- Every other line, the line ending, whether the file ends in a newline, the byte order mark and the order of the sections are kept byte for byte. Every other byte is left alone.
- It goes to a new temporary file in the same folder (`<file>.onelaunch-<pid>-<n>-<time>.tmp`), which is then renamed over the original.
- A switch never creates the settings file: a file with only the two sections loses every per-account setting, and the launcher does not sign in from it. With no settings file the switch is refused. A restore, a rollback included, puts a snapshot's copy back even where the file has gone since: that copy is the launcher's own whole file, not one with only the two sections.
- The saved sign-in is decrypted in memory inside the write step (`write_session`), where it is written once and dropped, and, only to see whether the vault opens it, in the vault check before a switch (`vault_closed` in `crates/ol-services/src/launch.rs`) and in the vault's own checks (when no vault probe is stored yet, as at the first start; at a reset of the vault; in `--doctor`). A restore decrypts a snapshot's sealed copy of the settings file, which holds a sign-in too, to write it back. It stays in memory and is never logged, shown or written anywhere but the settings file; plans and the UI show a SHA-256 fingerprint (its first 8 hex digits) and a length.

### Restore

- The snapshot holds each settings file that exists, as `Config/<folder>/GameUserSettings.ini`, sealed by the vault. How snapshots are kept and checked: [Launcher-file snapshots](../data-folder.md#launcher-file-snapshots).
- A restore writes each copy back over the file it was taken from, which must be one of the two settings files; a snapshot that names any other file is refused. A file the snapshot recorded as not there is left alone. The copies are written all or none.
- A restore is refused while the launcher runs: it rewrites `GameUserSettings.ini` while it runs, which would undo it.
- A rollback closes the launcher first and puts the snapshot back without a snapshot of its own. A launcher that will not close keeps the snapshot for the next start.

## Never read, never written

- Never read for the sign-in: `webcache_*` and `Saved\Data`.
- No registry value is written for Epic.
- No other Epic file is written.
