# Battle.net rules

The Battle.net client signs in from one cached token: a REG_BINARY value, a DPAPI blob, under `HKCU\Software\Blizzard Entertainment\Battle.net\UnifiedAuth`. It rewrites the value at every sign-in and deletes it at logout, and at its start it takes the token only for the login that is first in `Client.SavedAccountNames` of `Battle.net.config`. A switch puts the account's saved token in place (or removes the token, so the client opens on its login page), puts the login first in that list, restarts the client and confirms the sign-in from the client's own log. This page says what a switch and its restore read, what they write and what they never touch.

## Reads

`%APPDATA%`, `%LOCALAPPDATA%` and `%ProgramData%` are the folders Windows names for the current user.

| Value or file | What for | Limit | When it is missing |
| --- | --- | --- | --- |
| `%APPDATA%\Battle.net\Battle.net.config` | `Client.AutoLogin` as written, `Client.SavedAccountNames`, the client's version, each game's last play, and whether the file writes back to its own bytes | 4 MiB | An empty state, no error. A file that does not parse is left alone: its step is skipped and the plan warns |
| `%APPDATA%\Battle.net\<1 to 8 hex digits>.config`: the current account's, else the newest | What a window close does (`HideOnClose`, `DisplayExitPrompt`) | 4 MiB | No preferences |
| `%LOCALAPPDATA%\Battle.net\Logs\battle.net-<time>.log` | Sign-in, sign-out and game events | The last 8 MiB | No events |
| `%ProgramData%\Battle.net\Agent\product.db` | Installed products: codename, code and folder, at most 512 | 4 MiB | No products |
| `%ProgramData%\Battle.net\Agent\aggregate.json` | The health check alone | 4 MiB | The health check warns |
| `HKCU\Software\Blizzard Entertainment\Battle.net\UnifiedAuth` | Every REG_BINARY value whose data is an even run of hex digits, by name. A value of another type is not a token | | No token |
| `HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Battle.net`, `InstallLocation` | Detection, after the folder chosen in Settings | | The next place is tried |
| `HKLM\SOFTWARE\Classes\battlenet\shell\open\command`, default value | Detection: the folder of its first quoted program, then `C:\Program Files (x86)\Battle.net` | | The next place is tried |
| The keys under `HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall` whose uninstaller is Blizzard's | Installed products | | A key that cannot be read is passed over |

## Writes

Only two launcher-owned things are ever written, only by the switch (`run_switch` in `crates/ol-services/src/switch/battlenet.rs`), its rollback and `restore_backup`, and only after a snapshot. They go through `set_unified_auth`, `delete_unified_auth`, `write_battlenet_config` and `restore_battlenet` in `crates/ol-services/src/switch.rs`. They are written only while the client is closed; a client that something else started meanwhile stops the switch.

| Target | Change | When |
| --- | --- | --- |
| `UnifiedAuth` | A REG_BINARY value set under the name the saved sign-in recorded, and every other token value under the key deleted, as the client's own logout does. On a sign-out (no saved sign-in to use), every token value is deleted | The value is set only when it is absent or different; nothing is written when the key already holds just that token, or no token on a sign-out |
| `Battle.net.config` | The target login first in `Client.SavedAccountNames`: moved there, or added when it is not in the list, the others keeping their order | Only when the login is not first already |

How they are written:

- A saved sign-in, with its token bytes, is decrypted in memory whenever a switch plan is built (the preview on an account's page, the launch dialog's check and the switch itself), for the name of the value it goes under, after which the token is dropped unread; at the write (`write_registry`); and, only to see whether the vault opens it, in the vault check before a switch (`vault_closed` in `crates/ol-services/src/launch.rs`) and in the vault's own checks (when no vault probe is stored yet, as at the first start; at a reset of the vault; in `--doctor`). A restore decrypts a snapshot's sealed tokens (`meta.unifiedAuth`) to set them. The token bytes stay in memory and are never logged, shown or written anywhere but under `UnifiedAuth`; plans and jobs show the value's name, a length and a fingerprint. They are a DPAPI blob bound to this Windows user.
- `Battle.net.config` is rewritten only when the unmodified document writes back to the exact bytes it was read from. The layout is read off the file and reproduced: the line ending, the indent width of the first indented key, the newline after the last brace, `\/` escapes and the byte order mark. A file that does not, one that is not UTF-8 text, or one with no `Client` section is left alone ("does not round-trip through the JSON writer, so One Launch will not rewrite it", "has no Client section"), and the switch ends in the hand-over. Every other byte is left alone.
- It goes to a new temporary file in the same folder (`<file>.onelaunch-<pid>-<n>-<time>.tmp`), which is then renamed over the original.
- A switch never creates the file. When it is missing the step is skipped; the client writes it at its next exit. A restore, a rollback included, puts a snapshot's copy back even where the file has gone since: that copy is the client's own whole file, not one One Launch made up.

### Restore

- The snapshot holds `Battle.net.config` in the clear when it exists (it holds saved logins and no token), and `meta.unifiedAuth`: each token value by name, its bytes sealed by the vault. How snapshots are kept and checked: [Launcher-file snapshots](../data-folder.md#launcher-file-snapshots).
- A restore opens the recorded values first. A vault that cannot open them, or a record that is not a list of sealed hex tokens ("Snapshot meta has an unexpected shape"), stops the restore before anything is touched.
- Then the copy of `Battle.net.config` goes over the client's own; a snapshot that names any other file is refused. Then every recorded value is set under its name, and every other token value there is deleted. A snapshot without `unifiedAuth` puts back the file alone.
- A restore is refused while the client runs: it rewrites its token at a sign-in and `Battle.net.config` at exit, which would undo it.
- A rollback closes the client first and puts the snapshot back without a snapshot of its own. A client that will not close keeps the snapshot for the next start.
- After a lost DPAPI key no Battle.net snapshot restores.

## Never read, never written

- `Client.AutoLogin` ("Keep me logged in") is never written.
- Never touched: `Identity`, `EncryptionKey`, `Launch Options`, the `<hex>.config` files (read, never written), `CachedData.db`, `BrowserCaches\` and `%ProgramData%\Battle.net` (read, never written).
- No other Battle.net file or registry value is written.
