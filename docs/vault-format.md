# Vault layout

How One Launch's secrets sit on disk on Windows. The format is the one Electron 44.7.0's `safeStorage` (Chromium's os_crypt) writes, so a data folder the earlier (Electron) version wrote opens unchanged, and the Electron version can still open one the Rust app wrote. Every fact in the block below was measured on a scratch data folder the earlier version wrote. Values are described by length and prefix only; the wrapped key, and anything it decrypts, appears in no file of this repository.

```json layout
{
  "localState": "data/chromium/Local State",
  "notAt": "data/Local State",
  "encoding": "UTF-8 JSON",
  "keyPath": ["os_crypt", "encrypted_key"],
  "osCryptKeys": ["audit_enabled", "encrypted_key"],
  "keyEncoding": "base64",
  "wrappedPrefix": "DPAPI",
  "wrappedPrefixBytes": 5,
  "dpapiBlobStartsWith": "01 00 00 00 d0 8c 9d df 01 15 d1 11 8c 7a 00 c0 4f c2 97 eb",
  "unwrap": "CryptUnprotectData of the bytes after the prefix, current user, no entropy",
  "unwrappedKeyBytes": 32,
  "blobPrefix": "v10",
  "nonceBytes": 12,
  "tagBytes": 16,
  "overheadBytes": 31,
  "columns": ["accounts.secret_enc", "secrets.value_enc", "launcher_sessions.blob_enc"],
  "probe": { "key": "vault.probe", "value": "one-launch-vault-probe-v1" }
}
```

## Where the key is

- The key file is `chromium\Local State` in the data folder (`ol_vault::local_state_path`), not `Local State` at the top of the data folder. The `chromium` subfolder was the Electron version's session folder, where Chromium kept that file.
- `Local State` is a JSON object. Its `os_crypt` member held exactly two keys on the scratch folder: `audit_enabled` (a boolean) and `encrypted_key` (a string).
- `os_crypt.encrypted_key` is standard base64. Decoded, it is the 5 ASCII bytes `DPAPI` followed by a DPAPI blob; on the scratch folder the decoded value was 283 bytes (5 + 278) and the base64 text 380 characters. The DPAPI blob's length depends on the machine's DPAPI parameters; only its start is fixed: the version `01 00 00 00` and the DPAPI provider GUID bytes listed in the block.
- The blob unwraps with `CryptUnprotectData` for the current user, without entropy or prompt, to 32 bytes: the AES-256 key.
- The Electron version's Chromium wrote the key some seconds into a data folder's first session; a hard kill before that lost it. The Rust app makes the key itself when the folder has none: 32 random bytes, wrapped by DPAPI and written as `os_crypt.encrypted_key`, with the rest of `Local State` written back as it was.
- A key Windows will not unwrap for this user (a data folder copied from another PC or user) leaves the vault "Key lost". Clearing the stored secrets in Settings replaces it with a new key; what the old key sealed is lost.

## A stored value

| Bytes | Length | What |
| --- | --- | --- |
| 0 to 2 | 3 | ASCII `v10` |
| 3 to 14 | 12 | AES-GCM nonce, random per value |
| 15 to n-17 | UTF-8 length of the plaintext | ciphertext |
| n-16 to n-1 | 16 | GCM tag |

AES-256-GCM with no associated data. Every ciphertext column on the scratch folder (`accounts.secret_enc`, `secrets.value_enc`) was exactly 31 bytes longer than the UTF-8 plaintext, the empty string included (31 bytes). `launcher_sessions.blob_enc`, the `.enc` files of a backup snapshot and the small secrets in a snapshot's meta (base64 of the blob, such as a Battle.net token) are sealed the same way; the scratch folder held no session or snapshot, so those three were not measured. `testdata/takeover/vault/portable-v10.json` has vectors in this layout under a throwaway key; `ol-vault`'s tests open and seal every one of them.

## A value that is not a good v10 blob

The Rust codec refuses every such value as unreadable (`VAULT_UNREADABLE`): a value shorter than 31 bytes, one without the `v10` prefix, and one whose tag does not check. That includes the two cases the Electron version did not treat as errors.

What the Electron version's `safeStorage.decryptString` did with each case was measured on a throwaway profile, each case in a process of its own; the per-case results are the `electron` field of each failure in `portable-v10.json`.

- A wrong tag, ciphertext, nonce or key, or a blob cut short at 30 bytes or one byte short of whole: it throws "Error while decrypting the ciphertext provided to safeStorage.decryptString.", which the app turned into `VAULT_UNREADABLE`.
- The prefix `v11`: Chromium tries the bytes as a bare DPAPI blob, logs "Failed to decrypt: The data is invalid. (0xD)" (Windows' own message text) and throws the same error.
- Any other prefix (`v20`), or none: it throws "Error while decrypting the ciphertext provided to safeStorage.decryptString. Ciphertext does not appear to be encrypted."
- Zero bytes: it returns the empty string; no error.
- `v10` followed by fewer than 12 bytes (the prefix alone, or a cut inside the nonce): the process ends with `0xC0000409` after "out_of_range was thrown in -fno-exceptions mode"; nothing is thrown to the app.

## The probe

`crates/ol-services/src/vault_health.rs`:

- At start, when the vault is open and the `secrets` row `vault.probe` is absent, the app stores `one-launch-vault-probe-v1` there; it never overwrites one. When some stored value does not open with the key, it stores instead a `v10` value of 31 bytes that no key opens, so the vault reads as "Key lost" and the reset is offered.
- The status is `readable: null` when the vault is unavailable or there is no probe, `true` when the probe decrypts to that constant, `false` when it decrypts to anything else or does not decrypt, or when the key does not unwrap.
- The reset (Settings, "clear the stored passwords and sign-ins") runs only on a vault that reads as "Key lost". It replaces a key Windows will not unwrap, removes every stored password, sign-in and secret that does not open (counting those it keeps because they do), logs a WARN with the counts and stores a fresh probe.
