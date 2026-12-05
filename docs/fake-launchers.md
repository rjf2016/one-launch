# Fake launchers

A build with the feature `fake` can run the app on simulated launchers. Steam, Epic, Battle.net and Riot then exist only in the process and in a scratch folder: an in-memory registry and process table, simulated clients, and a file port that reaches only that folder and the `backups` folder of the data folder. Nothing in such a run can reach a real launcher. The code is in `ol-sim` (`crates/ol-sim/src/scenario.rs`) and `ol-platform-fake`; the app's side is `crates/ol-app/src/fake.rs`.

## Running the app on them

```
cargo run --locked -p ol-app --features fake -- --data-dir=<scratch>\data --fake-launchers=<scratch>\launchers --fake-scenario=<scenario folder> --fake-fixtures=<launcher fixtures folder>
```

- `--fake-launchers` names the folder of a laid-down scenario. `--fake-scenario` and `--fake-fixtures` go together: they lay the scenario down there when the folder is new or empty, and are left out on later runs.
- The folder belongs to the fake launchers. One that holds anything but a scenario's own entries (`scenario.json`, `knobs.json`, `steam`, `epic`, `battlenet`, `riot`, `localappdata`, `appdata`, `programdata`, `games`, `nowhere`) is refused, and so is one whose launcher programs are not empty files.
- The committed scenarios are `all-four`, `none` and `unowned`.
- A data folder without accounts gets the scenario's accounts, settings and saved sign-ins, all made up.
- The clock is the system's, so a switch takes real seconds. A game the fake Battle.net or Riot client starts quits by itself after 20 s.
- The title bar says FAKE LAUNCHERS.
- A build without the feature does not know these arguments.

## Laying down a scenario

`lay_down` copies `scenario.json` into the target folder and writes every entry of its `files`:

- `"@fixtures/<path>"`: a copy of that file from the launcher fixtures folder.
- `{"inline": "<text>"}`: the text, with `{root}` replaced by the target folder and `{root:vdf}` by the same path with each backslash doubled.
- any other string: that text as the file's content (`""` is an empty file).

A path that leaves the folder (a `..` part, a drive, a leading slash) is refused.

## `scenario.json`

| Field | Type | Meaning |
| --- | --- | --- |
| `version` | `1` | Required |
| `installed` | array of `"steam"`, `"epic"`, `"battlenet"`, `"riot"` | Which simulated launchers exist. Required |
| `files` | object: relative path to a file spec | Files to lay down (see above) |
| `registry` | object: `"HIVE\\key\\name"` to a string, a number (a DWORD) or `"binary:<hex>"` | Applied over each launcher's default registry |
| `processes` | `{running[], table[{name, pid, path}], shutdownPolls, startFails[], elevated[], reappearsAfterPolls{image: n}}` | The process table. `shutdownPolls` defaults to 2. A running Riot game is `table: [{"name": "VALORANT-Win64-Shipping", "pid": 1, "path": null}]` |
| `knobs.steam` | `{expiredSessions[], wrongPassword, loginVerdict, selfUpdateMs, reactMs, signInWhenAskedMs, signInAs, runningAs}` | The Steam client |
| `knobs.epic` | `{expired[], rotateOnStart, signInError, reactMs, signInWhenAskedMs, signInAs, runningAs}` | The Epic Games Launcher |
| `knobs.battlenet` | `{rejected[], rotateOnSignIn, reactMs, signInWhenAskedMs, signInAs, runningAs, updatesPending[], gamesRunning[], gameQuitsAfterMs}` | The Battle.net client |
| `knobs.riot` | `{rejected[], rotateOnStart, authError, reactMs, signInWhenAskedMs, signInAs, staySignedIn, runningAs, updatesPending[], directLaunch, pressPlayFails, pressPlayIgnored, dependencyUpdateMs, gameQuitsAfterMs}` | The Riot Client |
| `knobs.updates.story` | `ready`, `up-to-date`, `unsigned`, `bad-signature`, `hash-mismatch`, `no-manifest`, `http-503` or `offline` | The release feed the updater sees. Without it there is no feed |
| `timing.<launcher>` | object: name to milliseconds | Overrides of the adapters' waits (below) |
| `onDisk` | `{epic?: <launcher id>, battlenet?: <launcher id>}` | Which account the sign-in already on disk belongs to |
| `seed` | `{settings?, accounts?[{launcher, displayName, login, launcherUid?, password?}], sessions?[{launcher, login, launcherUid, blob or refreshToken}]}` | Applied once to a data folder with no accounts. A Riot session is seeded from a `refreshToken` alone; the simulated client builds the whole session file around it |

Booleans default to false and numbers to unset, except `knobs.riot.rotateOnStart` and `knobs.riot.staySignedIn`, which default to true, and `reactMs`, which defaults to 0. `selfUpdateMs` below zero never finishes.

What some knobs do:

- `signInWhenAskedMs`, `signInAs`: once the client shows its sign-in page, the simulated user signs in by hand after that long, as that account.
- `runningAs`: the account the client is signed in as when the run begins.
- `rejected`, `expired`, `expiredSessions`: saved sign-ins the client refuses at its start.
- `rotateOnStart`, `rotateOnSignIn`: the client writes a new session or token at each start or sign-in.
- `updatesPending`: games the client says need an update; a launch only opens their page.
- `gamesRunning` (Battle.net): games already running outside the client.
- `gameQuitsAfterMs`: the simulated user quits a game that long after it starts.
- Riot `staySignedIn`: the user ticks "Stay signed in". Without it the client writes `riot-client: null` when it exits.
- Riot `directLaunch`: a start with the launch arguments starts the game once signed in. Off, the client only opens the game's page.
- Riot `pressPlayFails`: the client refuses the launch request its Play button sends. `pressPlayIgnored`: it takes the request and starts nothing.
- Riot `dependencyUpdateMs`: each launch request finds the client checking what the product needs for that long (the `DependencyUpdate` patch state and the refusal "Product is not up to date") before the game's page comes up.

## `knobs.json`

`knobs.json` in the same folder is read over the scenario at every start:

- `processes` and each `knobs.<launcher>` are merged field by field, `knobs.json` winning.
- `knobs.updates.story` from `knobs.json` wins.
- `timing.<launcher>` is the defaults below, then the scenario's, then `knobs.json`'s.
- Every other field of `knobs.json` is ignored.

## Default timings

Short waits, so a fake switch is over in seconds: `pollMs`, `logPollMs` and `processPollMs` 100, `shutdownMs` 3000, `killGraceMs` 1000, `restartWatchMs` 500, `cleanExitWatchMs` 200, `restartSettleMs` 2000, `captureMs` 3000, `startupMs` 5000, `signInMs` 8000, `guardMs` 8000, `updateMs` 20000, `manualSignInMs` 30000, `readyGraceMs` 300, `launchConfirmMs` and `playConfirmMs` 2000.

## What a fake run does not keep

The fake registry is built afresh from the scenario at every start. What a switch wrote there (Steam's `AutoLoginUser`, Battle.net's token under `UnifiedAuth`) is gone after a restart. The files under the fake launchers' folder stay.
