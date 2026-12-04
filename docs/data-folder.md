# The data folder

Everything One Launch keeps for itself lives in one folder. The installed app uses `OneLaunch` under the roaming AppData folder, as Windows names it (`%APPDATA%\OneLaunch` on most PCs). A build made on a PC refuses to start without `--data-dir=<folder>`, and refuses that folder when it is the real one or inside it.

Installed copies of the Electron version of One Launch (1.0.0-beta.2) are taken over in place: the app opens the folder that version left and goes on using it. So the folder's layout, the database schema, the vault format and the files below must stay readable by both. Change none of them without a plan for existing installs.

## Layout

| Path (under the data folder) | What |
| --- | --- |
| `onelaunch.db`, with `onelaunch.db-wal` and `onelaunch.db-shm` while open | The database |
| `chromium\Local State` | The vault key, wrapped by Windows DPAPI for the current user |
| `switch.json` | The switch journal: there only during a switch, or after a run that ended in one |
| `backups\<launcher>\<snapshot id>\` | Copies of launcher files taken before a switch |
| `backups\db\onelaunch-<time>.db` | Copies of the database, the newest 5 |
| `backups\takeover\` | What the folder held before this app's first start on it |
| `artwork\<game id>\<kind>.<ext>` | Cached game artwork |
| `logs\onelaunch.log`, `logs\onelaunch.1.log` to `onelaunch.5.log` | The log |

A start creates the folder and its `artwork`, `backups` and `logs` folders when they are missing.

## The database

SQLite, opened by `ol-store` (`crates/ol-store/src/open.rs`).

Each open sets `busy_timeout` to 5000 ms, `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `secure_delete = ON` and `temp_store = MEMORY`, runs `PRAGMA quick_check`, and proves the file can be written with a `BEGIN IMMEDIATE` that writes `user_version` back and rolls back. Then the migrations run.

Errors, by code:

| Code | When |
| --- | --- |
| `DB_CORRUPT` | SQLite reports the file damaged or not a database, or `quick_check` is not `ok` |
| `DB_UNAVAILABLE` | The file is locked by another program, read-only, or cannot be opened |
| `DB_TOO_NEW` | `user_version` is above the newest migration this build knows |

A database that cannot be opened ends the start with an error box, before the window opens.

### Migrations

The schema version is `PRAGMA user_version`; a new file reads 0. Migrations are forward-only and run in order, each in its own transaction that also sets `user_version`. The SQL of each is kept byte for byte in `crates/ol-store/src/migrations.rs`, because SQLite stores a table's `CREATE` statement as written, and a taken-over database must end at the same schema. Never edit a migration; add a new one.

| Version | Name | What it does |
| --- | --- | --- |
| 1 | `initial` | Creates `accounts`, `games`, `artwork`, `launch_history`, `settings`, `secrets`, with a `CHECK` limiting `launcher` to `steam`, `epic`, `battlenet` |
| 2 | `library_artwork` | Adds `games.needs_update` and `games.last_played_at`; creates `artwork_attempts` |
| 3 | `launcher_sessions` | Creates `launcher_sessions` |
| 4 | `launcher_check_dropped` | Rebuilds `accounts`, `games` and `launcher_sessions` without the launcher `CHECK`, so a launcher can be added without a migration. Runs with foreign keys off and a `foreign_key_check` before commit |
| 5 | `artwork_launcher_source` | Rebuilds `artwork` with `launcher` added to the allowed sources |

A database made by the current start gets the setting `whatsNew.lastSeen` set to the running version, so a fresh install never shows What's New.

### Schema at version 5

Timestamps are ISO-8601 text. Ids are UUIDv4 text.

`accounts`

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT | PRIMARY KEY |
| `launcher` | TEXT NOT NULL | No `CHECK`; reads skip unknown launcher ids |
| `display_name` | TEXT NOT NULL | |
| `login` | TEXT NOT NULL | Unique per launcher, enforced in code, not by an index |
| `secret_enc` | BLOB | The password, sealed by the vault |
| `launcher_uid` | TEXT | The launcher's own id for the account |
| `tags` | TEXT NOT NULL DEFAULT `'[]'` | JSON array |
| `notes` | TEXT NOT NULL DEFAULT `''` | |
| `last_used_at` | TEXT | |
| `created_at` | TEXT NOT NULL | |
| `updated_at` | TEXT NOT NULL | |

Index `idx_accounts_launcher (launcher)`.

`games`

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT | PRIMARY KEY |
| `launcher` | TEXT NOT NULL | No `CHECK` |
| `launcher_game_id` | TEXT NOT NULL | |
| `name` | TEXT NOT NULL | |
| `install_path` | TEXT | |
| `installed` | INTEGER NOT NULL DEFAULT 1 | 0 when a scan no longer finds the game |
| `last_seen_at` | TEXT NOT NULL | |
| `needs_update` | INTEGER NOT NULL DEFAULT 0 | |
| `last_played_at` | TEXT | |

`UNIQUE (launcher, launcher_game_id)`; index `idx_games_launcher (launcher)`.

`artwork`

| Column | Type | Notes |
| --- | --- | --- |
| `game_id` | TEXT | PRIMARY KEY, `REFERENCES games(id) ON DELETE CASCADE` |
| `source` | TEXT NOT NULL | `CHECK (source IN ('steamgriddb', 'steamcdn', 'manual', 'launcher'))` |
| `grid_path`, `hero_path`, `logo_path` | TEXT | Paths relative to `artwork\`, such as `<game id>/grid.jpg` |
| `fetched_at` | TEXT | |

`artwork_attempts`: `game_id` TEXT PRIMARY KEY `REFERENCES games(id) ON DELETE CASCADE`, `attempted_at` TEXT NOT NULL, `error` TEXT NOT NULL. The last failed artwork lookup per game, so a miss is not retried at every start.

`launch_history`: `id` TEXT PRIMARY KEY, `game_id` TEXT NOT NULL, `account_id` TEXT NOT NULL (neither is a foreign key), `launched_at` TEXT NOT NULL, `result` TEXT NOT NULL `CHECK (result IN ('ok', 'failed', 'cancelled'))`. Index `idx_launch_history_launched_at (launched_at DESC)`.

`settings`: `key` TEXT PRIMARY KEY, `value` TEXT NOT NULL. Every value is text; `ol-model` parses it. The keys are `dryRun`, `logLevel`, `artwork.autoFetch`, `backups.keep`, `epic.launchUri`, `battlenet.launch`, `steam.autoLogin`, `riot.pressPlay`, `play.hideToTray`, `steam.path`, `epic.path`, `battlenet.path`, `riot.path`, `window.bounds`, `window.closeToTray`, `firstRun.dismissed`, `updates.auto`, `whatsNew.enabled`, `whatsNew.lastSeen`, and the two preferences `sidebar` (`expanded` or `collapsed`) and `library.sort` (`lastPlayed` or `name`).

`secrets`: `key` TEXT PRIMARY KEY, `value_enc` BLOB NOT NULL (sealed by the vault, never plain text), `updated_at` TEXT NOT NULL. The keys are `steamgriddb.apiKey`, `diagnostics.roundtrip` and `vault.probe`.

`launcher_sessions`

| Column | Type | Notes |
| --- | --- | --- |
| `account_id` | TEXT | PRIMARY KEY, `REFERENCES accounts(id) ON DELETE CASCADE` |
| `launcher` | TEXT NOT NULL | No `CHECK` |
| `launcher_uid` | TEXT | |
| `blob_enc` | BLOB NOT NULL | The saved sign-in, sealed by the vault |
| `fingerprint` | TEXT NOT NULL | SHA-256 hex |
| `captured_at` | TEXT NOT NULL | |
| `verified_at` | TEXT | |
| `stale_reason` | TEXT | Set when the launcher refused the saved sign-in |

Index `idx_launcher_sessions_fingerprint (launcher, fingerprint)`.

### Copies of the database

After the window's first paint, the app copies the live database with SQLite's backup API to `backups\db\onelaunch-<ISO time with ':' replaced by '-'>.db` and deletes all but the newest 5. A copy holds secrets sealed under this Windows user's vault key, so restored on another PC or for another user they cannot be read. There is no restore button: a user copies a file back by hand.

## The takeover copy

Before its first start on a data folder, the app copies `onelaunch.db`, its `-wal` and `-shm` files and `chromium\Local State` into `backups\takeover\`, so the files an earlier copy left can be put back by hand. The folder is the mark that this was done: once it exists, no later start copies again. The copy is made in `backups\takeover.partial\` and renamed when complete. A folder with no database gets an empty `backups\takeover\`. If the copy cannot be made after 10 tries 300 ms apart, `backups\takeover\` is made holding one empty file, `not-kept`. The code is `keep_for_rollback` in `crates/ol-services/src/data_folder.rs`.

## The vault

Every secret (passwords, saved sign-ins, the SteamGridDB key, the vault probe) is sealed before it is written. The key is the `os_crypt` entry `encrypted_key` in `chromium\Local State`, wrapped with DPAPI for the current Windows user. Sealed values use Chromium's os_crypt `v10` layout (AES-256-GCM). The code is `ol-vault`; reading `Local State` keeps every key the app does not know.

Sealed at rest: `accounts.secret_enc`, `secrets.value_enc`, `launcher_sessions.blob_enc`, sensitive files in launcher-file snapshots (`<relative>.enc`), and Battle.net token values inside snapshot manifests.

A value that cannot be sealed fails with `VAULT_UNAVAILABLE`; nothing is ever stored in plain text instead. A value that cannot be opened fails with `VAULT_UNREADABLE`.

## The switch journal (`switch.json`)

A record of a switch in progress, kept as a file so it outlives a damaged or locked database. The code is `crates/ol-services/src/journal.rs`.

Pretty-printed JSON:

| Field | Meaning |
| --- | --- |
| `version` | `1`; anything else makes the file unreadable |
| `jobId` | The launch job's id: 1 to 64 hex digits and dashes |
| `launcher` | The launcher id |
| `accountId` | One Launch's account id, same shape. No login, display name or launcher account id is ever written |
| `startedAt` | ISO time the job began |
| `updatedAt` | ISO time of the last write |
| `backupId` | The snapshot id, or `null` until the snapshot exists, which is always before the first launcher write |
| `stepId` | The step running when last written, or `null` |
| `rollbackFailed` | `true` when the switch failed and putting its snapshot back failed too |

- Written before the adapter is called, updated when the snapshot exists and at each step, removed when the switch settles.
- Each write goes to `switch.json.<pid>.tmp` and is renamed over `switch.json`.
- A file that does not read is renamed to `switch.json.unreadable`, so it is reported once.
- At the next start, a journal with `backupId` `null` is removed (nothing was written). Otherwise the app offers to put the snapshot back. The recovery dialog says the switch stopped while signing in when `stepId` is one of `start`, `wait`, `verify`, `login`, `manual`, `recapture`, and while writing otherwise.

## Launcher-file snapshots

Before a switch changes a launcher's files or registry values, it takes a snapshot under `backups\<launcher>\<id>\`. The code is `crates/ol-services/src/backup.rs`.

- The id is the creation time in ISO-8601 with `:` replaced by `-`, such as `2026-01-31T12-34-56.789Z`, so ids sort by age. A second snapshot in the same millisecond gets `-2`, `-3` and so on. Only an id of that shape is ever joined onto a path.
- The folder holds `manifest.json` and the copied files at their relative paths. A file that holds a sign-in is stored sealed by the vault, as `<relative>.enc`.
- `manifest.json` holds `version` (`1`), `launcher`, `createdAt`, `reason` (shown to the user, such as "Before switching to ..." or "Before restoring ..."), `files[]` (each with `relative`, `source`, `existed`, `bytes`, `sha256` of the stored copy, and `encrypted`), `meta` (small values put back with the files) and, for a pinned snapshot, `pinned` (the reason).
- A restore checks every stored copy against its SHA-256 and refuses a snapshot that names a file the launcher does not own.

What each launcher's snapshot holds:

| Launcher | Files | `meta` |
| --- | --- | --- |
| Steam | `config/loginusers.vdf`, in the clear | `AutoLoginUser` and `RememberPassword`, the values under `HKCU\Software\Valve\Steam` |
| Epic | `Config/<folder>/GameUserSettings.ini`, sealed | none |
| Battle.net | `Battle.net.config`, in the clear (it holds saved logins, no token) | `unifiedAuth`: each value under `HKCU\Software\Blizzard Entertainment\Battle.net\UnifiedAuth`, sealed |
| Riot | `Data/RiotGamesPrivateSettings.yaml`, sealed | none |

A snapshot is pinned ("Holds a sign-in that no One Launch account owns") when it holds the only copy of a sign-in that belongs to no account.

Retention: after each snapshot, the launcher's ordinary snapshots beyond the setting `backups.keep` (default 20, at least 1) and its pinned ones beyond 10 are deleted, oldest first. The snapshot just taken, and the one a restore is about to use, are never deleted.

## The log

`logs\onelaunch.log`, rotated at 1 MiB into `onelaunch.1.log` to `onelaunch.5.log`. Each line is `<ISO time> <LEVEL> [<scope>] <message>`, then the fields as JSON when there are any. The level follows the setting `logLevel`. Passwords, tokens, account names, emails, launcher account ids and paths are masked before a line is written (`ol_services::log`, `ol_model::redact`).

## Artwork

`artwork\<game id>\` holds at most one file per kind: `grid`, `hero` and `logo`. The app writes `jpg`, `png` or `webp`, whatever the server or the file name says. The database stores the path relative to `artwork\` with forward slashes, `<game id>/<kind>.<ext>`. A manual image may be at most 20 MiB.

## Outside the data folder

| Where | What |
| --- | --- |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `OneLaunch` | Start with Windows: the quoted exe path followed by ` --start-hidden`. Turning it on or off also removes the value `OneLaunch` under `...\Explorer\StartupApproved\Run`, Windows' own on/off flag for it |
| `HKCU\Software\37275e3e-77ba-54aa-bc32-31551d28dc0d`, value `InstallLocation` | The installer's per-user install record. The app reads it to tell whether it runs as an installed copy |
