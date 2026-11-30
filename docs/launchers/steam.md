# Steam rules

Steam keeps its own list of the accounts it remembers, so One Launch stores no Steam session. A switch tells Steam which remembered account to sign in as, or starts Steam on its sign-in form. This page says what a switch and its restore read, what they write and what they never touch.

## Reads

`<install>` is the Steam folder detection found. Registry values are read as absent when they are not there.

| Value or file | What for | Limit | When it is missing |
| --- | --- | --- | --- |
| `HKCU\Software\Valve\Steam\SteamPath` (REG_SZ) | Detection, after the folder chosen in Settings | | The next place is tried |
| `HKCU\Software\Valve\Steam\SteamExe` (REG_SZ) | Only respells the `steam.exe` of `SteamPath`; a value that names anything else is passed over | | `<install>\steam.exe` |
| `HKLM\SOFTWARE\WOW6432Node\Valve\Steam\InstallPath` (REG_SZ) | Detection, then `C:\Program Files (x86)\Steam` | | The next place is tried |
| `HKCU\Software\Valve\Steam\AutoLoginUser` (REG_SZ) | The plan and the snapshot | | Absent |
| `HKCU\Software\Valve\Steam\RememberPassword` (REG_DWORD) | The plan and the snapshot | | Absent |
| `HKCU\Software\Valve\Steam\ActiveProcess\ActiveUser` (REG_DWORD) | The SteamID3 of the account signed in, to confirm a sign-in. Steam does not clear it when it exits | | Absent |
| `HKCU\Software\Valve\Steam\RunningAppID` (REG_DWORD) and `...\Apps\<appid>\Name` | The game that runs, 0 when none | | No game |
| `<install>\config\loginusers.vdf` | The accounts Steam remembers, the target's block, the rewrite | 1 MiB | The plan warns and only the sign-in form is left; the account list fails |
| `<install>\steamapps\libraryfolders.vdf` | Extra library folders | 1 MiB | The main folder alone |
| `<library>\steamapps\appmanifest_<appid>.acf` | Installed games | 1 MiB each | That game is skipped |
| `<install>\logs\steamui_login.txt` | The sign-in outcome | The last 512 KiB of what Steam added since the mark | Empty |
| `<install>\logs\bootstrap_log.txt` | Whether Steam is updating itself | The last 512 KiB of what Steam added since the mark | Empty |

- `AutoLogin` and `MostRecent` in `loginusers.vdf` mean the same: current clients write `AutoLogin`, older ones `MostRecent`.
- A `loginusers.vdf` that is not UTF-8 text refuses the switch. One that does not parse is treated as remembering no accounts.
- A value a switch writes must be absent or of the type it writes. Otherwise the switch and the restore are refused, with a sentence that names the value and never its data.
- Every account name and persona name read from `loginusers.vdf` is masked in the log.

## Writes

Only the switch (`run_switch` in `crates/ol-services/src/switch/steam.rs`), its rollback and `restore_backup` write, through `write_login_users`, `set_auto_login_user`, `set_remember_password` and `restore_steam` in `crates/ol-services/src/switch.rs`. They write only while Steam is closed, and only after a snapshot. A Steam that something else started meanwhile stops the switch. Only a switch to an account Steam remembers, with "Remember me" on, writes; one that starts Steam on its sign-in form writes nothing.

| Target | Change | When |
| --- | --- | --- |
| `<install>\config\loginusers.vdf` | Every `AutoLogin` or `MostRecent` line set to `"1"` in the target's block and to `"0"` in every other block of the top-level `users` block. A block with neither key gets an `"AutoLogin"` line before its closing brace, with the indentation and key/value separator of the last key seen in that block (two tabs each by default) | Only when the rewrite changes something; skipped when nothing would change |
| `HKCU\Software\Valve\Steam\AutoLoginUser` | REG_SZ, the target's `AccountName` as `loginusers.vdf` spells it | Only when the current value differs, compared case-insensitively |
| `HKCU\Software\Valve\Steam\RememberPassword` | REG_DWORD 1 | Only when the value is not already 1 |

How `loginusers.vdf` is written:

- It is read again just before the write: Steam has just exited and may have rewritten it.
- The text is rewritten line by line. The line ending (CRLF if the file holds any CRLF, else LF), the order, the indentation and every unknown key are kept byte for byte. Every other byte is left alone.
- A rewrite that would not read back as the target alone marked most recent is refused, and nothing is written.
- It goes to a new temporary file in the same folder (`<file>.onelaunch-<pid>-<n>-<time>.tmp`), which is then renamed over the original.

The switch journal hears of the snapshot at the first of these writes, so a switch that writes nothing leaves nothing to recover.

### Restore

- The snapshot holds `config/loginusers.vdf` in the clear, and `AutoLoginUser` and `RememberPassword` as they were when it copied the file, after Steam had exited. How snapshots are kept and checked: [Launcher-file snapshots](../data-folder.md#launcher-file-snapshots).
- A restore puts the copy over `loginusers.vdf` of the install in use now; a snapshot that names another file is refused. Then each of the two values the snapshot recorded is set back, and one it recorded as absent is deleted.
- A restore is refused while `steam.exe` runs: Steam rewrites `loginusers.vdf` when it exits, which would undo it.
- A rollback closes Steam first and puts the snapshot back without a snapshot of its own. A Steam that will not close keeps the snapshot for the next start.

## Never read, never written

- Never read: `%LOCALAPPDATA%\Steam\local.vdf` (the token store).
- `LastOwner` in an app manifest is read past and never used.
- The password is never written: it is fetched from the vault at the moment of the start and passed only as a `steam.exe` argument (`-login <login> <password>`). It is never printed.
- No other Steam file or registry value is written.
