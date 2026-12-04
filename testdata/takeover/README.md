# Takeover test data

What the database and the vault must match so that an installed Electron copy (1.0.0-beta.2) is taken over in place by the Rust app, and an Electron build can still open the data folder after it. The installer and updater side is `docs/installer-contract.md`; the vault's format is `docs/vault-format.md`.

| Path | What | Read by |
| --- | --- | --- |
| `migrations/v1.json` to `v5.json` | The schema after each migration step | `ol-store`'s tests (`v{step}.json`) |
| `migrations/v1-oldest-migrated.json` | `testdata/fixtures/db/onelaunch-v1-oldest.db` after a full migration of a copy | `ol-store`'s tests |
| `vault/portable-v10.json` | AES-256-GCM vectors in the `v10` layout under a throwaway key, and the blobs a codec must refuse, each with what the Electron version did with it | `ol-vault`'s tests |

## Using the vectors

`vault/portable-v10.json`: `key.base64` is the 32-byte key; each `valid` entry gives `nonce`, `ciphertext`, `tag` and the whole `blob` (`v10` + nonce + ciphertext + tag) in base64 and the `plaintext` as a string. A codec must decrypt every `blob` to its `plaintext`, and encrypting `plaintext` with that key and `nonce` must give `blob` exactly. Each `failures` entry is a blob a codec must refuse (`wrong-key` with `otherKey`); its `electron` field says what Electron 44.7.0 did with it: `safeStorage` (measured) and `app` (what the Electron app made of it). Two cases were not errors in Electron: zero bytes decrypted to the empty string, and `v10` with fewer than 12 more bytes ended the process. The Rust codec refuses both, like every other entry of `failures`, as unreadable.

## The same-machine cross-read

DPAPI output is bound to the Windows user and the machine, so no DPAPI-wrapped key is ever committed. Both directions are checked on a GitHub-hosted runner by the installer checks (`installer/tests/README.md`): `takeover.ps1` runs the Electron release until its data folder and vault probe exist, takes it over, and has `--doctor` read the Electron vault key; `rollback.ps1` installs the Electron release over a Rust install that has run and checks what Electron logs when it starts on that data folder.

## The migration dumps

Each file is one JSON object:

- Step `k` (1 to 5) is a new, empty database with WAL and `foreign_keys = ON`, after the first `k` migrations.
- `user_version` is `PRAGMA user_version`.
- `master` is `SELECT type, name, tbl_name, sql FROM sqlite_master` (no `rootpage`, which depends on the data), sorted by `type`, then `name`; `sql` is SQLite's stored text, `null` for automatic indexes.
- `tables` has one entry per `master` row of type `table`, in the same order, each with `PRAGMA table_info("<name>")`, `PRAGMA index_list("<name>")` and `PRAGMA foreign_key_list("<name>")` (rows as objects with SQLite's column names, in SQLite's order).
- `v1-oldest-migrated.json`: a copy of `testdata/fixtures/db/onelaunch-v1-oldest.db` after a full migration; `migration` is what the migration reported and `equalsFreshV5` whether its dump equals `v5.json`'s (it does).

The tests compare `user_version` and `master`. The schema stays at `user_version` 5 (`docs/installer-contract.md`, A5), so `v5.json` is the schema to keep.
