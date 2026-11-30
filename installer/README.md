# Installer

- `nsis/`: electron-builder 26.15.3's NSIS templates, copies of `upstream/templates/`. They are never edited; the installer build and an xtask test fail when they differ from that copy. `include/StdUtils.nsh` is fetched at build time.
- `installer.nsh`: One Launch's include as `upstream/installer.nsh` holds it, unchanged, then two additions: `customCheckAppRunning`, which finds the app by its image name without WMI, and `preInit`, which takes the installer out of the folder it was started in, so that the old uninstaller can remove that folder at a takeover. The installer build and an xtask test refuse any other change.
- `tools.json`: the NSIS bundles and the npm package the build downloads, each pinned by its digest. The build refuses the list unless it is exactly the bundles `upstream/plugins.json` names and the one package that gives `StdUtils.nsh`, each under a plain name of its own.
- `upstream/`: electron-builder's NSIS templates and One Launch's include as electron-builder compiled them, the reference the build checks `nsis/` and `installer.nsh` against, with the defines, plug-ins and held-back template it pins; see `upstream/README.md`.
- `notices/`: the licences of what is compiled into the app but is not a crate (Lucide's icons); `cargo xtask notices` adds each file after the crates.

The installer is built and run on GitHub's runners only: `cargo xtask installer` refuses anywhere else. It writes `target\installer\out\OneLaunch-<version>-setup.exe` and `latest.yml`, and its last line in the log is `Built installer: OneLaunch-<version>-setup.exe, <size> bytes, SHA-512 <base64> ...`. Two workflows build it: `installer`, on a pull request, which keeps nothing; and `release`, on a version tag, which attaches the installer and its unsigned `latest.yml` to its run.

## Making a release

The owner's steps, on the owner's PC; agents never run any of them. Nothing reaches a user before the owner's last answer: a tag only starts a build, and a draft is not public.

Releases are made in this repository, `rjf2016/one-launch`: its releases are the feed every installed copy asks, Electron and Rust alike. The Electron app's source, and its releases up to 1.0.0-beta.2, are in `rjf2016/one-launch-electron`.

1. Tag the commit of `main` to release with `v` and the version of `crates/ol-app`, and push the tag: `git tag v<version> <commit>`, then `git push origin v<version>`. Only the owner can create a tag here. The `release` workflow starts. It refuses a tag that is not on `main`, that is not `v<version>`, or whose version is not above the latest published release (`cargo xtask verify-tag`); then it builds the installer, runs the five checks of `installer/tests` on that file, and attaches `OneLaunch-<version>-setup.exe` and the unsigned `latest.yml` to the run under the name `OneLaunch-v<version>`, for three days. A run that fails attaches nothing. Nothing was published, so delete the tag (`git push origin :refs/tags/v<version>`, then `git tag -d v<version>`), fix `main` and tag again.
2. When the run is green, with the tagged commit checked out: `cargo run --locked -p xtask --features release -- release`. Type the passphrase when `openssl` asks, and the version when the command asks whether to publish.

What the command does, in this order, stopping at the first thing that does not hold:

- It finds the newest `release` run of the tag. The run must have passed, and must have built the commit the tag is on in this checkout.
- It reads the SHA-512 from the one `Built installer: OneLaunch-<version>-setup.exe, ...` line of the run's log, and prints it with the run's address.
- It refuses a version that is already published, or that is not above the latest published release.
- It downloads the run's attachment under `target\releases\<version>` and prints the installer's path. To try the installer first, do it before typing the passphrase.
- It signs `latest.yml`, and only for an installer that hashes to the value the log printed. `openssl` opens the key and asks for the passphrase itself.
- It makes the draft with the installer, the signed `latest.yml` and the notes. The draft never holds an unsigned manifest.
- It downloads the draft again and holds it to the pinned keys and to the SHA-512 of the log. A draft with any other file is refused.
- It shows what it checked and asks for the version to be typed. Anything else leaves the draft; the command run again checks that draft and asks again, and signs nothing.
- After the answer it checks the draft, and that no higher release was published meanwhile, once more.
- It publishes the draft as a full release, the latest one, and then downloads and checks the published files once more, and that no release is above this one.

Where the command stopped decides what is left:

- Before the draft: nothing was signed that left the PC, and nothing was uploaded. Fix what the error names and run the command again.
- After the draft, before the publishing: the draft is on GitHub, signed, and not public. Run the command again, which checks that draft and signs nothing, or delete the draft on GitHub.
- After the publishing: the release is public, and the error says what does not hold. For files that do not check out, delete the release on GitHub at once. For a release that is not named the latest, or a higher one beside it, set the right release as the latest on the releases page. When the error is only that GitHub could not be read, check by hand: `gh release download v<version> --repo rjf2016/one-launch --dir <empty folder>`, then `verify-manifest` on the two files, and look at which release the page names the latest.

GitHub publishes whatever the draft holds at that moment. The last check of the draft comes right before the publishing, but nothing ties the two together: someone who can write to this repository and changes the draft in between gets it published, and the check afterwards is what finds it.

The command takes three paths, each from a flag or, without the flag, from a variable of the owner's environment: the key file (`--key`, `ONELAUNCH_RELEASE_KEY`), `openssl.exe` (`--openssl`, `ONELAUNCH_RELEASE_OPENSSL`) and `gh.exe` (`--gh`, `ONELAUNCH_RELEASE_GH`). Set once, for example `setx ONELAUNCH_RELEASE_GH "C:\Program Files\GitHub CLI\gh.exe"`, they leave the command without arguments.

The two programs are named by their full paths (for `openssl.exe`, for example `C:\Program Files\Git\usr\bin\openssl.exe` in a recent Git for Windows; it must be OpenSSL 3.0 or newer). A bare `openssl` or `gh` is refused: Windows would look for it in the tool's own folder before PATH, and the one is handed the key file and asks for the passphrase, the other publishes as the owner. The command prints both paths, and the version `openssl` reports, before the passphrase is asked; check them.

The key file and its passphrase never leave the owner's hands. No secret is stored on GitHub either: the `release` workflow only reads, and it creates no release. A published release is never signed again; a fix is a new version.

The SHA-512 comes from the log of the `release` run (the step that ran `cargo xtask installer`), never from the downloaded files, a release page or `latest.yml`. The installer and `latest.yml` travel side by side, and whoever can replace one can replace both so that they agree with each other; the run's log is written by the build itself.

The notes are the version's What's New entry, written as Markdown; `--notes <file>` gives other notes. A version without an entry, and without that file, is refused.

A release is published as a full release, never as a pre-release: the installed copies ask GitHub for the latest release, and GitHub never names a pre-release there. The command sets both, and stops with an error when GitHub does not list the release as the latest afterwards.

`sign-manifest` and `verify-manifest` (`cargo run --locked -p xtask --features release -- <command>`, each prints its usage) do the signing and the check of a downloaded release alone, for a release made by hand.
