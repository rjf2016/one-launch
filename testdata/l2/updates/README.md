# Update transcripts

What the updater does on each condition of its feed: the update states it passes through, every request it makes to the feed, its timers, and the log lines it writes. Recorded from the Electron version of the app, 1.0.0-beta.3, built from commit f25111bf7445cd8d7ef95d5067b46fe6bb920d24 of its source, on a loopback test feed, with the fake launchers `none` and a scratch data folder. Each condition was recorded three times, and the three agreed once normalised. `crates/ol-services/tests/update_recordings.rs` replays every one and checks that every `.json` here is replayed.

## Files

| Path | What |
| --- | --- |
| `<condition>.json` | One transcript per condition, 23 in all |

## Conditions

| Condition | Feed | Ends |
| --- | --- | --- |
| `up-to-date` | A manifest naming the running version | `up-to-date` |
| `update-ready` | The signed fixture manifest and its installer, sent in three parts | `ready`; Restart to update installs with a relaunch |
| `unsigned` | The fixture manifest without `signature` and `keyId` | `failed` verify, `unsigned` |
| `wrong-key` | The signed manifest with its key id changed to one no key has | `failed` verify, `unknown-key` |
| `hash-mismatch` | The signed manifest, but other bytes of the same length as the installer | `failed` download |
| `network-failure` | Nothing listens on the feed port | `failed` check, could not be reached |
| `no-keys` | The signed manifest; the build trusts no key | `failed` verify, `no-keys` |
| `not-an-object` | `latest.yml` is a YAML scalar | `failed` check; `direct` holds the manifest check's own verdict |
| `web-installer` | `packages` added | `failed` verify, `unsupported` |
| `file-count` | Two file entries | `failed` verify, `unsupported` |
| `file-entry` | The file entry is a string | `failed` verify, `malformed` |
| `admin-rights` | `isAdminRightsRequired: true` | `failed` verify, `unsupported` |
| `version-format` | `version: 1.0.0-beta.4+build.7` | `failed` verify, `malformed` |
| `file-name` | `url: downloads/<file>` | `failed` verify, `malformed` |
| `file-sha512` | The file entry has no `sha512` | `failed` verify, `malformed` |
| `file-size` | The file entry has no `size` | `failed` verify, `malformed` |
| `signature-format` | `signature: 'not-a-signature'` | `failed` verify, `malformed` |
| `key-id-format` | The key id in upper case | `failed` verify, `malformed` |
| `bad-signature` | The version changed after signing | `failed` verify, `bad-signature` |
| `auto-off-in-flight` | Automatic updates switched off while the background check waits for `latest.yml` | `idle`: the check completes its request and downloads nothing; a manual check then downloads, and the update is left for a restart |
| `auto-off-during-download` | Automatic updates switched off while the background download waits for the installer, then on again | `idle`, then 15 s later a background check to `ready`, installed at quit without a relaunch |
| `feed-http-503` | Every request answered HTTP 503 | `failed` check |
| `no-manifest` | `latest.yml` answered HTTP 404 | `failed` check |

Every manifest is the fixture `testdata/fixtures/updates/latest.yml` (or `latest-unsigned.yml`), as text, with one edit; `feed.manifest` is the exact text served. The only key is the throwaway one in `testdata/fixtures/updates/README-keys.json`.

## A transcript

```json
{
  "condition": "unsigned", "title": "...", "group": "core | refusal | behaviour",
  "app": { "version": "1.0.0-beta.3", "mode": "...", "clock": "<the instant the recording's clock started at>" },
  "feed": { "url": "http://127.0.0.1:{port}/", "listening": true, "keys": ["<key id>"], "manifest": "<latest.yml as served, or null for a 404>",
            "installer": { "path": "/<file>", "bytes": 50, "text": "...", "matchesManifest": true } },
  "recorded": {
    "steps": [ { "step": "timer", "by": "the first-check timer", "states": [], "requests": [], "timers": [], "log": [] } ],
    "dataFolder": { "devAppUpdateYml": "...", "updateCache": [], "updateInfoJson": null, "updaterIdFile": false }
  }
}
```

- `feed.status` is set when the feed answers every request with that status; `feed.paced` and `feed.autoOffAt` say what the feed held. `direct` (only `not-an-object`) is the manifest check called on the loaded value itself, because the feed's check fails before the manifest check is reached.
- `steps` in order. `start` is the app starting, up to the first-check timer being armed; `timer` is that timer's background check, 15 s later; `manual` is the Check for updates button, with its `answer`; `auto-on` is automatic updates switched on; `timer-again` is the check that timer arms; `install` is Restart to update, to the exit; `quit` is closing the window to the exit, with `exit` the code. `actions` are the calls the recording made inside a step and when (the log level set to `debug` at the start of every recording, `updates.auto` where a condition switches it).
- `states`: the distinct update states in the order they were seen within the step. The step a state belongs to is the step it was first seen in.
- `requests`: every request that reached the feed in the step, in arrival order: `method`, `path`, `query`, `headers`, `transport`, and `answer`: the status and byte count the feed sent, or `held` with the step during which the connection closed.
- `timers`: the update timer: `arm` with its delay in ms, `fire`, `clear`.
- `log`: the lines of the scopes `main:updates` (the update service) and `main:updater` (the download engine of the recorded version), with level. A line with `exact: true` was written by the update service and is split into `message` and `meta`; a line with `exact: false` is the engine's own text, whole, as `text`.
- `dataFolder`: what the run left: the feed settings file, the files under `update-cache` with their sizes, `update-cache/pending/update-info.json`, and whether a `.updaterId` was written.

## Placeholders

| Placeholder | Stands for |
| --- | --- |
| `127.0.0.1:{port}` | The feed's port, a free one per recording |
| `<t32>` | The `noCache` query value added to every manifest request (`Date.now()` in base 32) |
| `<ts>` | An ISO time that differed between recordings (`checkedAt`) |
| `{data}`, `{scratch}` | The recording's data folder and its scratch folder |
| `{repo}` | The source folder of the recorded version, in the engine's stack traces |

`downloading` at 100 percent is taken out of every recording: it is reported as the body ends and replaced within milliseconds, so only some recordings see it. Every other state is in every recording because the feed held its answer until the state before had been seen.

## Comparing

`update_recordings.rs` serves each condition's `feed.manifest` and installer bytes from a scripted GitHub release (`GET /latest.yml` in a recording stands for the latest-release lookup and then that release's `latest.yml`, `GET /<installer>` for the release's download), holds each answer until the state before it has been seen, as the recordings did, and drives the same steps on a fake clock started at `app.clock`.

- The scripted GitHub answers the latest-release lookup with `{"tag_name":"v1.0.0-beta.4"}` at once; its redirects have tests of their own in `update_check.rs` and `update_download.rs`.
- A feed that is not listening fails every request with a connection failure. Such a request never reached a feed, so it is not counted, as the recording counts none.
- A feed with `feed.status` answers every request with that status, so the check ends at its first request: a recorded `GET /latest.yml` answered with that status stands for the first of its two requests alone.
- `manifest: null` means the latest release is answered and `latest.yml` is a 404.
- Lines of the scope `main:updater` are the recorded version's download engine or its test feed, and have no counterpart here; they are left out.
- `feed.keys` names the trusted keys by id, `[]` for none; the running version is the recording's `app.version`.

Exact, per step:

- `states`, in order, after collapsing repeats and dropping `downloading` at 100 percent; `checkedAt` is any ISO time with milliseconds.
- The number, order and path of `requests`, every one a `GET`.
- `timers`: the first check 15000 ms after start, a background check re-arms 21600000 ms, a manual check never arms one, `ready` and switching automatic updates off leave none armed, switching them on arms 15000 ms, quitting clears an armed one.
- `main:updates` log lines with `exact: true`: level, message and meta, in order.
- The texts in `failed` states, the `answer` of a manual check, and an `exit` of 0.

At the end the pending folder holds the installer alone after `ready`, and nothing after a failure or a cancel.

Not compared: `log` lines with `exact: false` and the `main:updater` scope (the recorded version's engine, its wording, its stack traces and its DEBUG lines; it logs its errors at WARN, never ERROR), `query`, `headers` and `transport`, and the rest of `dataFolder`.

## What the transcripts show

- A background check that finds an update after automatic updates were switched off goes back to `idle` without downloading, but its request for `latest.yml` was made and answered.
- Switching automatic updates off during a background download cancels it (`update download cancelled: automatic updates turned off`) and the state goes `idle`. In `auto-off-during-download` the recorded installer request stayed open until the app quit; the app's cancel ends the request and removes its temp file, and the request still counts as made.
- A checksum mismatch is a `download` failure with "the downloaded file does not match the release".
- A manifest that is not an object fails the version check first, as a `check` failure ("… does not have a valid semver version: \"undefined\""), so "the release manifest is not an object" is never shown.
- A refused connection is one `check` failure per check, with no retry.
