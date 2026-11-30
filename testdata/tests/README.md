# Adapter goldens

The full result of every adapter call a recorded adapter test made, recorded from the Electron version of the app, 1.0.0-beta.3, built from commit f25111bf7445cd8d7ef95d5067b46fe6bb920d24 of its source. The plans tests of `ol-adapters` (`crates/ol-adapters/tests/steam_plans.rs`, `battlenet_plans.rs`, `riot_plans.rs`) build the machine each test ran on and hold the Rust adapter's dry-run plans and preflights against these results.

## Files

| Path | What |
| --- | --- |
| `goldens/<id>.json` | One recorded test: every `preflight`, `switchAccount` and `restoreBackup` call it made, in call order, with its full result. 18 in all: 5 Steam, 6 Battle.net, 7 Riot |
| `capture.json` | The clock the tests ran under, how many runs were compared, and every normalisation rule with the paths it touched. The `goldens` count of a rule is over the whole recorded set, not only the 18 kept here |

## Goldens

```json
{
  "id": "T-steam-adapter-…",
  "file": "test/steam-adapter.test.ts",
  "suite": ["SteamAdapter.switchAccount (dry run)"],
  "name": "…",
  "calls": [
    { "launcher": "steam", "method": "switchAccount", "args": [{ "id": "acct-1" }, { "dryRun": true }], "outcome": "returned", "result": {} }
  ]
}
```

- `id` is `T-<file>-<hash>`: `<file>` is the test file's name without `.test.ts`, `<hash>` the first 10 hex characters of the sha256 of the JSON text of `[file, suite, name]`. `file`, `suite` (the enclosing groups, outermost first) and `name` name the recorded test, a test of that source; the plans tests refer to a golden by its id.
- `calls` holds the calls on the four launcher adapters, made from the test or from the services it drives, in the order they were made.
- `launcher` is the adapter's id. `args` are the arguments as passed, encoded when the call was made.
- `outcome` is `returned` (with `result`) or `threw` (with `error`).
- `error` is the thrown value: `name`, `message`, and every own property of the error (`code`, `runningGame`, `path` and so on) and its `cause`, encoded like any value; never the stack.
- A result is encoded when the call settles, so a later change to the object by the test does not show.

### Encoding

Plain JSON values are as they were. Everything JSON drops or cannot carry exactly is an object with one `$` key:

| Wrapper | Stands for |
| --- | --- |
| `{"$undefined": true}` | `undefined`, as a property value, an argument or an array item (a hole too) |
| `{"$date": "<ISO>"}` | A `Date`, as `toISOString()` prints it; `null` for an invalid date |
| `{"$bytes": "<base64>"}` | A byte buffer |
| `{"$number": "NaN"}` | `NaN`, `Infinity`, `-Infinity` or `-0` |
| `{"$utf16": [..]}` | A string holding a lone surrogate, as UTF-16 code units |
| `{"$error": {"name", "message", ..}}` | An error inside a value |
| `{"$function": "<name>"}` | A function (a callback such as `onProgress`); its name only |
| `{"$object": "<class>", "value": {..}}` | An instance of a class that is not `Object` (`AbortSignal` in `args`), with its own enumerable properties |
| `{"$map": [[k, v], ..]}`, `{"$set": [..]}` | A `Map` or `Set`, in insertion order |
| `{"$bigint": "<digits>"}`, `{"$symbol": "<description>"}`, `{"$promise": true}`, `{"$circular": true}` | The rest |

Of these, the 18 goldens hold only `$function`. No recorded object has a key starting with `$`, so a `$` key is always a wrapper. Key order is the order the app built the object in.

### Placeholders

The tests were run several times (`capture.json` says how many) with the temp folder on a fresh scratch folder each time, and the goldens are what all runs agree on once these rules are applied. `capture.json` lists every rule with each path it touched.

| Placeholder | Replaces | When |
| --- | --- | --- |
| `{tmp}`, `{tmpB}`, .. | The test's own temporary folders, named in the order the calls first mention them, written raw, lower-case with forward slashes, VDF-escaped or JSON-escaped; matching ignores case, so a path the app lower-cased (Steam's install folder) is `{tmp}\steam\…` | Always |
| `{temp}` | The temp folder itself, where a path names it without a test folder | Always |
| `@acct:<launcher>:<login>` | An account id the services generated (a UUID), wherever it appears | Only where the id differed between runs; a fixed id such as `acct-1` stays |
| `@game:<launcher>:<launcherGameId>` | A game id the library generated | Same |
| `<ts>` | An ISO timestamp (also the `-` form backup ids use) | Only at the paths where the runs differed, as listed in `capture.json`; a path is a JSON pointer with `*` for every array position, so a fixed timestamp at the same pointer is masked too |

The 18 goldens use `{tmp}`, `@acct:` and `<ts>` only. To compare a Rust result with a golden, the plans tests apply the same rules to it: their own scratch folder as `{tmp}`, however its letters are cased, the generated ids as the aliases, `<ts>` where the golden has it.

### Clock

The tests ran with the clock starting at `capture.json`'s `clock` and running on from there. Results that depend on today's date (a remembered session's age, a stale flag) are what they were at that instant, so the plans tests set their clock to the same instant.
