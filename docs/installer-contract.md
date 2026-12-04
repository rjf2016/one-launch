# Installer contract: installer and updater

What the Rust installer, uninstaller, updater and app satisfy so that an installed Electron copy (1.0.0-beta.2) updates to the Rust app through its own updater, and an Electron build can later replace a Rust one. Each assertion has an id; the installer checks under `installer/tests/` print the id of every assertion they check (`installer/tests/README.md`).

Section U describes what the Electron copy does at update time. Section I describes electron-builder's stock NSIS installer: the Rust installer is compiled from the same templates (`installer/nsis/`, equal byte for byte to `installer/upstream/templates/`) with One Launch's include and two additions (`installer/README.md`), so what I says of the stock installer holds for the Rust one unless a line says otherwise.

## How to read a citation

- `templates/<file>` is a file of `installer/upstream/templates/`, electron-builder 26.15.3's NSIS templates byte for byte, so a cited line is that line of the vendored copy. The one exception is `include/StdUtils.nsh`, which is recorded by digest in `installer/upstream/templates-held-back.json` and fetched at build time.
- `upstream/installer.nsh` is `installer/upstream/installer.nsh`, One Launch's include as the Electron build compiled it. `installer/installer.nsh` is the same file followed by the Rust installer's two additions.
- `app-builder-lib/out/...` and `electron-updater/out/...` are files of those npm packages at the versions the Electron build used: app-builder-lib 26.15.3 (electron-builder 26.15.3) and electron-updater 6.8.10. The Electron app itself was Electron 44.7.0.
- `${NAME}` is an NSIS define; the values the build passes are in `installer/upstream/defines.json`. `<GUID>` is `37275e3e-77ba-54aa-bc32-31551d28dc0d`. `<v>` is a release version.

## Check methods

| Tag | Meaning |
| --- | --- |
| `static` | A read of the cited source suffices; a reviewer or a test over the vendored file can confirm it. |
| `argv` | The command line of a spawned process, caught on a hosted runner (or in a unit test of the Rust updater with the spawn stubbed). |
| `runner-reg` | A registry read on a GitHub-hosted runner after the step. |
| `runner-fs` | Files and shortcuts on a GitHub-hosted runner after the step. |
| `runner-proc` | Process behaviour on a GitHub-hosted runner (what is waited for, ended, started). |
| `runner-exit` | The exit code of an installer or uninstaller on a hosted runner. |
| `unit` | A Rust unit test, with vectors from `testdata/`. |
| `owner` | Only the owner can check it (section O). |

## U. What the Electron copy does at update time

**U1** The Electron copy starts the installer from its `quit` event, after `will-quit` has closed the database. It calls electron-updater's `install(isSilent = true, isForceRunAfter = relaunch)` (`electron-updater/out/BaseUpdater.js:42-68`). Check: `static`.

**U2** The argv is exactly `--updated`, `/S`, and `--force-run` only when `relaunch` is true, in that order; the executable is the downloaded installer (`electron-updater/out/NsisUpdater.js:101-113`). `relaunch` is true only after "Restart to update". Check: `argv`.

**U3** The process is spawned with `detached: true`, `stdio: 'ignore'`, no `env` (so the app's environment is inherited), and `unref()`; the call returns once a pid exists (`electron-updater/out/BaseUpdater.js:129-147`). Check: `argv`.

**U4** The installer path is `%LOCALAPPDATA%\one-launch-updater\pending\<file>`, where `<file>` is the base name of the manifest's `files[0].url` (for this project `OneLaunch-<v>-setup.exe`): the cache root is `LOCALAPPDATA` (`electron-updater/out/AppAdapter.js:6-20`), the folder is `updaterCacheDirName` from `resources\app-update.yml` (`electron-updater/out/AppUpdater.js:542-556`), which electron-builder sets to the package name plus `-updater` (`app-builder-lib/out/appInfo.js:126-128`, `app-builder-lib/out/publish/PublishManager.js:198-201`), and the file sits in its `pending` subfolder (`electron-updater/out/DownloadedUpdateHelper.js:30-32`, `electron-updater/out/AppUpdater.js:573-589`). Check: `static`, `runner-fs`.

**U5** No `/D=` is passed: the app never sets `installDirectory` (`electron-updater/out/NsisUpdater.js:114-117`). No `--package-file=` is passed: there is a package file only for a web installer, which the build disables and the app's manifest check refuses (`electron-updater/out/NsisUpdater.js:118-122,40-43`). Check: `argv`.

**U6** No elevation in the normal path: `elevate.exe` is used when `files[0].isAdminRightsRequired` is true, which the app's manifest check refuses before any download (`electron-updater/out/NsisUpdater.js:123-130`), and also when the plain spawn fails with `EACCES` or `UNKNOWN`, through `resources\elevate.exe`, which electron-builder copies into every NSIS build unless `packElevateHelper` is false (`electron-updater/out/NsisUpdater.js:131-138`, `app-builder-lib/out/targets/nsis/nsisUtil.js:56-89`). On `ENOENT` it opens the installer through `shell.openPath` instead (`electron-updater/out/NsisUpdater.js:139-143`). Check: `static`.

**U7** No Authenticode check: `verifySignature` returns at once when `app-update.yml` has no `publisherName` (`electron-updater/out/NsisUpdater.js:84-100`), and electron-builder writes one only when a signing certificate or `signtoolOptions.publisherName` is configured (`app-builder-lib/out/publish/PublishManager.js:202-207`, `app-builder-lib/out/codeSign/windowsSignToolManager.js:18-29`); the Electron build configures neither. Check: `static`; `runner-fs` (read `resources\app-update.yml` of the public release).

**U8** Before a download counts, electron-updater requires a version that is semver-greater than the running one (equal is "no update"; lower is refused because `allowDowngrade` is false) (`electron-updater/out/AppUpdater.js:339-363`), and the downloaded bytes must match `files[0].sha512` (`electron-updater/out/AppUpdater.js:559-566,644-655`). The app adds the Ed25519 manifest check before the download starts and its own SHA-512 check after it. Check: `static`, `unit`.

**U9** A `stagingPercentage` in `latest.yml` is honoured: every copy sends the staging id `00000000-0000-0000-0000-000000000000`, so a percentage above 0 lets every copy update and 0 lets none (`electron-updater/out/AppUpdater.js:314-332`). Check: `static`.

**U10** The download first tries `<installer url>.blockmap` and the old version's blockmap (the new URL with the new version replaced by the old) and falls back to a full download on any error on Windows (`electron-updater/out/NsisUpdater.js:47-51`, `electron-updater/out/providers/Provider.js:22-26`, `electron-updater/out/AppUpdater.js:660-735`). A release therefore needs no blockmap for clients. The differential path also reads `%LOCALAPPDATA%\one-launch-updater\installer.exe`, the copy the stock installer leaves (I4.10). Check: `static`.

**U11** The Electron release flow's signing script refused a draft without `<installer>.blockmap`. The Rust release tooling (`cargo xtask release`, `installer/README.md`) requires none: a release publishes the installer and `latest.yml` only, which every client can update from (U10). Check: `static`.

## I. Installer contract

The installer is electron-builder's assisted NSIS installer (`oneClick: false`, per-user, folder choice allowed) with `upstream/installer.nsh` included. The registry key is `HKCU\Software\<GUID>` (`templates/multiUser.nsh:8`), the uninstall key `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\<GUID>` (`templates/multiUser.nsh:9`). `<GUID>` is UUIDv5 of `appId` in electron-builder's namespace (`app-builder-lib/out/targets/nsis/NsisTarget.js:28,157-158`); the Rust app holds it as `INSTALLER_GUID` (`crates/ol-services/src/install.rs`).

### I1. Init (`.onInit`)

**I1.1** The installer requests user level, not admin: `INSTALL_MODE_PER_ALL_USERS` is undefined (`templates/installer.nsi:20-28`). Check: `static`.

**I1.2** Unless it is the UAC inner instance, it calls `CreateMutex(NULL, TRUE, "<GUID>")`; on `ERROR_ALREADY_EXISTS` (183) it brings the other installer's window to the front and aborts (`templates/installer.nsi:72-74`, `templates/include/allowOnlyOneInstallerInstance.nsh:11-30`). The name has no `Global\` prefix, so the mutex is per session. The uninstaller creates no mutex (`templates/uninstaller.nsh:5-36`). Check: `static`; `runner-proc` (a second installer started while one runs leaves at once).

**I1.3** The install mode comes from the registry: a value `InstallLocation` under `HKLM\Software\<GUID>` marks a per-machine install, under `HKCU\Software\<GUID>` a per-user one; `/allusers` or `/currentuser` on the command line overrides both; per-user only (or neither) selects per-user (`templates/assistedInstaller.nsh:84-154`). Check: `static`.

**I1.4** Per-user: `$INSTDIR` is `HKCU\Software\<GUID>\InstallLocation` when set, else `<UserProgramFiles>\OneLaunch` (the `UserProgramFiles` known folder, falling back to `%LOCALAPPDATA%\Programs`), and a `/D=` anywhere on the command line overrides it (`templates/multiUser.nsh:21-56,105-141`). `OneLaunch` is `${APP_FILENAME}` (`installer/upstream/defines.json`, `app-builder-lib/out/targets/nsis/NsisTarget.js:166`). Check: `static`, `runner-reg`.

**I1.5** Then `customInit` from `upstream/installer.nsh` runs: when the folder came from the registry and ends in `\One Launch` (compared case-insensitively, LogicLib `==`), it becomes the same parent plus `\OneLaunch` (`templates/installer.nsi:79-81`, `upstream/installer.nsh:2-18`). The wizard does the same in the install-mode page's leave function (`upstream/installer.nsh:20-33`). Check: `static`, `runner-fs`.

**I1.6** `/S` (NSIS's own silent switch) skips every page; the licence and directory pages are also skipped with `--updated` (`templates/common.nsh:110-121`, `templates/assistedInstaller.nsh:13-26`). Check: `runner-proc`.

**I1.7** A silent run against a per-machine install (`hasPerMachineInstallation` = 1) that is not elevated re-launches itself elevated through UAC and quits (`templates/installer.nsi:99-121`). So `$INSTDIR` comes from `HKCU\Software\<GUID>\InstallLocation` only when no `HKLM` install location exists or `/currentuser` is given; with an all-users install, a silent update reads `HKLM` and elevates. The Rust installer keeps this path from the templates. The Rust updater runs only for a per-user install (R1), so an update it starts never asks for admin rights. Check: `static`.

**I1.8** Flags are tested with `${StdUtils.TestParameter}` for `updated`, `force-run`, `keep-shortcuts`, `no-desktop-shortcut`, `delete-app-data`, `allusers`, `currentuser` (`app-builder-lib/out/targets/nsis/NsisTarget.js:579`, `app-builder-lib/out/targets/nsis/nsisScriptGenerator.js:29-38`), and with `${GetOptions}` (FileFunc, case-insensitive) for `/allusers`, `/currentuser` in init and `/S`, `--delete-app-data` in the uninstaller (`templates/assistedInstaller.nsh:122-133`, `templates/uninstaller.nsh:12-16,219-221`). How StdUtils matches a `--name` token is in the plugin binary and cannot be read here. Check: `runner-proc` (run the installer with `--updated` and see that pages and the uninstall flags follow it).

### I2. Wait for the app (`CHECK_APP_RUNNING`)

**I2.1** Runs in the install section unless this is the UAC inner instance (`templates/installSection.nsh:35-37`), and in the uninstaller's `un.onInit` when silent (`templates/uninstaller.nsh:1-3,18-19`). Check: `static`.

**I2.2** `upstream/installer.nsh` defines no `customCheckAppRunning`, so the Electron installer uses the stock check (`templates/include/allowOnlyOneInstallerInstance.nsh:5-8,32-43`, `upstream/installer.nsh:1-57`). The Rust installer's `installer/installer.nsh` defines one (I2.4). Check: `static`.

**I2.3** The stock check first checks that `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe` has `Get-CimInstance` and that the process execution policy is not `Restricted` (`templates/include/allowOnlyOneInstallerInstance.nsh:35-36,45-62`). Check: `static`.

**I2.4** With PowerShell available, the stock check takes "running" to mean any process from `Get-CimInstance -ClassName Win32_Process` (WMI) whose `Path` starts with `$INSTDIR`, case-insensitively; it is stopped with `Stop-Process -Id <pid>`, and forced with `-Force` (`templates/include/allowOnlyOneInstallerInstance.nsh:64-67,81-95`). Without it, `tasklist` filtered to this user and the image name `OneLaunch.exe`, then `taskkill /IM OneLaunch.exe` excluding its own pid, `/F` when forced (`templates/include/allowOnlyOneInstallerInstance.nsh:68-78,96-101`). The Rust installer does not use WMI or `tasklist`: its `customCheckAppRunning` finds `OneLaunch.exe` by image name in a Toolhelp snapshot of the installer's own session (every session for an all-users install), asks a Rust copy to quit through its message-only window, and ends by force only the processes it found (`installer/installer.nsh`). Check: `static`.

**I2.5** Sequence of the stock check (`templates/include/allowOnlyOneInstallerInstance.nsh:105-164`): skipped when the installer's own image name is `OneLaunch.exe`; with `--updated`, sleep 300 ms; look; if running: with `--updated` sleep 1 s (without, a message box whose silent default is OK); stop (not forced); sleep 300 ms; then up to two rounds of: look, and if still running sleep 1 s, force, look, and if still running sleep 2 s; after the second round a retry/cancel box whose silent default is Cancel, which quits the installer. So a silent run that cannot close the app quits without installing. Check: `runner-proc`.

### I3. Run the old uninstaller

**I3.1** `uninstallOldVersion` reads `UninstallString` from the uninstall key in the install's root (`SHELL_CONTEXT`, `HKCU` for per-user); with none it does nothing (`templates/include/installUtil.nsh:142-164`, `templates/installSection.nsh:52-53`). The executable is the first quoted string of that value; the folder is `InstallLocation`, else the uninstaller's parent folder (`templates/include/installUtil.nsh:166-182`). Check: `static`.

**I3.2** The uninstaller is copied to `$PLUGINSDIR\old-uninstaller.exe` (the installer's temp plug-ins folder) and run with `ExecWait '"<copy>" /S /KEEP_APP_DATA <args> _?=<InstallLocation>'`, where `<args>` is `/currentuser` (per-user), then ` --keep-shortcuts` when I5.1 holds, then ` --updated`, or ` --delete-app-data` instead of ` --updated` when the installer itself was given `--delete-app-data` (`templates/include/installUtil.nsh:184-224`). If the copy cannot be started it runs the original in place with the same arguments (`templates/include/installUtil.nsh:227-231`). Check: `argv`.

**I3.3** A non-zero exit is retried after 1 s, at most five runs; then a retry/cancel box whose silent default is Cancel (`templates/include/installUtil.nsh:212-239`). A non-zero last result makes the installer exit with code 2 (`templates/include/installUtil.nsh:128-133`). If neither copy could be started, the installer logs it and carries on installing over the old files (`templates/include/installUtil.nsh:124-126,241-242`). Check: `runner-exit`.

**I3.4** For an all-users install the per-user key is also uninstalled in a second pass (`templates/installSection.nsh:55-58`). Check: `static`.

**I3.5** `/KEEP_APP_DATA` is read nowhere in the templates. App data survives because the uninstaller deletes `%APPDATA%\OneLaunch` and `%APPDATA%\one-launch` only with `--delete-app-data`, or with `DELETE_APP_DATA_ON_UNINSTALL` defined and no `--updated`, and neither the Electron build nor the Rust one defines it (`templates/uninstaller.nsh:216-248`, `installer/upstream/defines.json`, `xtask/src/installer/script.rs`). So `/KEEP_APP_DATA` is inert. Check: `static`.

**I3.6** What the old (stock) uninstaller does with these flags, in order (`templates/uninstaller.nsh:5-36,145-259`): silent from `/S`; waits for the app (I2); picks the mode from `/currentuser` and reads `$INSTDIR` from `InstallLocation`; runs `customUnInstall`, which with `--updated` leaves the Run values alone (`upstream/installer.nsh:52-57`); with `--updated` renames every file of `$INSTDIR` into `$PLUGINSDIR\old-install` and, if one is busy, puts them back and aborts; then removes `$INSTDIR` recursively; without `--keep-shortcuts` removes the AUMID registration, the old desktop link and the old Start-menu link; deletes nothing under `%APPDATA%` (I3.5); deletes the uninstall key and `HKCU\Software\<GUID>`. Check: `runner-fs`, `runner-reg`.

### I4. Extract and register

**I4.1** Files are extracted with `Nsis7z` into `$PLUGINSDIR\7z-out` and copied into `$INSTDIR`, retried five times, then a retry/cancel box whose silent default is Retry, then an in-place extract as a last resort (`templates/include/extractAppPackage.nsh:1-17,92-138`). Check: `runner-fs`.

**I4.2** `Uninstall OneLaunch.exe` is written into `$INSTDIR` (`templates/include/installer.nsh:100`, `templates/common.nsh:16-17`). Check: `runner-fs`.

**I4.3** `HKCU\Software\<GUID>`: `InstallLocation` = `$INSTDIR`, `KeepShortcuts` = `true`, `ShortcutName` = `One Launch` (all REG_SZ); no `MenuDirectory` (no `MENU_FILENAME`) (`templates/include/installer.nsh:103-109`). Check: `runner-reg`.

**I4.4** Uninstall key `DisplayName` = `One Launch <v>` (`${UNINSTALL_DISPLAY_NAME}`, suffix empty for both modes) (`templates/include/installer.nsh:111-119`, `app-builder-lib/out/targets/nsis/NsisTarget.js:473`). Check: `runner-reg`.

**I4.5** `UninstallString` = `"<INSTDIR>\Uninstall OneLaunch.exe" /currentuser`; `QuietUninstallString` = the same plus ` /S` (`templates/include/installer.nsh:121-123`). Check: `runner-reg`.

**I4.6** `DisplayVersion` = `<v>`; `DisplayIcon` = `<INSTDIR>\OneLaunch.exe,0` (no `UNINSTALLER_ICON`) (`templates/include/installer.nsh:125-130`). Check: `runner-reg`.

**I4.7** `Publisher` = `rjf2016` (`${COMPANY_NAME}`, the package's `author`) and `Comments` = `Launch any game, from any launcher, on any account.` (`${APP_DESCRIPTION}`) (`templates/include/installer.nsh:132-138`, `app-builder-lib/out/targets/nsis/NsisTarget.js:167,490-493`). No `HelpLink`, `URLInfoAbout`, `URLUpdateInfo` or `Readme`: the package names no homepage (`templates/include/installer.nsh:140-154`). Check: `runner-reg`.

**I4.8** `NoModify` = 1 and `NoRepair` = 1 (REG_DWORD); `EstimatedSize` (REG_DWORD, KiB) = `${ESTIMATED_SIZE}`, the unpacked size the build computed (`templates/include/installer.nsh:156-167`, `app-builder-lib/out/targets/nsis/NsisTarget.js:256-259`). Check: `runner-reg`.

**I4.9** The values are written after the old uninstaller has deleted both keys (I3.6, `templates/uninstaller.nsh:250-254`, `templates/installSection.nsh:52-67`), so after a takeover only what the new installer writes exists. Check: `runner-reg`.

**I4.10** The installer copies itself to `%LOCALAPPDATA%\one-launch-updater\installer.exe` (`${APP_INSTALLER_STORE_FILE}`), the base file of a later differential download (`templates/include/installer.nsh:88-96`, `app-builder-lib/out/targets/nsis/NsisTarget.js:502`). The Rust installer does the same. Check: `runner-fs`.

### I5. Shortcuts

**I5.1** Shortcuts are kept when the installer runs with `--updated` (folder choice is allowed, so without `--updated` the keep path is off), `HKCU\Software\<GUID>\KeepShortcuts` read `true` before the old uninstaller ran, and `$INSTDIR\OneLaunch.exe` exists (`templates/installSection.nsh:40-50`, `templates/include/installUtil.nsh:84-93`). On that path an existing link under an old name is renamed to the new one and given the AUMID; nothing is created (`templates/include/installer.nsh:189-247`). Check: `runner-fs`.

**I5.2** Otherwise `$SMPROGRAMS\One Launch.lnk` and, unless `--no-desktop-shortcut`, `$DESKTOP\One Launch.lnk` are created, target `$INSTDIR\OneLaunch.exe`, icon index 0, description `${APP_DESCRIPTION}`, AUMID `dev.onelaunch.app` set with `WinShell::SetLnkAUMI` (`templates/common.nsh:84-108`, `templates/include/installer.nsh:189-247`). Check: `runner-fs`.

### I6. Run value

**I6.1** After files, registry and shortcuts, `customInstall` reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `OneLaunch`; when it exists and either the install is for all users or its first characters are not exactly `"<INSTDIR>\OneLaunch.exe"` (with the quotes, compared case-insensitively), it deletes that value and `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` value `OneLaunch` (`templates/installSection.nsh:81-83`, `upstream/installer.nsh:35-50`). Check: `runner-reg`.

**I6.2** Neither the installer nor the uninstaller ever writes the Run value; the app writes it (Start with Windows) with the exe path, the argument `--start-hidden` and the name `OneLaunch`. So the Rust exe is `OneLaunch.exe` in the same folder and accepts `--start-hidden`, which starts it hidden only with close-to-tray on (`crates/ol-services/src/window.rs`). Check: `static`, `runner-reg`.

**I6.3** The uninstaller deletes both values unless it runs with `--updated` (`upstream/installer.nsh:52-57`). Check: `runner-reg`.

### I7. Relaunch

**I7.1** The new app is started only when the run is silent and has `--force-run`: `HideWindow`, then `${StdUtils.ExecShellAsUser}` of the launch link with verb `open` and the argument `--updated` (`templates/installSection.nsh:85-89,104-110`, `templates/common.nsh:123-132`). Check: `runner-proc`.

**I7.2** The launch link is `$SMPROGRAMS\One Launch.lnk` when it exists after I5, else `$INSTDIR\OneLaunch.exe` (`templates/installSection.nsh:71-75`). Check: `runner-proc`.

**I7.3** The Electron app ignored `--updated`; its only other flags were `--data-dir=` and `--start-hidden`. The Rust app starts normally with `--updated` on its command line. Check: `runner-proc`.

### I8. Rust uninstaller

**I8.1** It must accept the stock command lines: `/S`, `/currentuser`, `/allusers`, `--updated`, `--keep-shortcuts`, `--delete-app-data`, `/KEEP_APP_DATA` (accepted and ignored) and `_?=<dir>` (NSIS: run in place for that folder, wait-able, last argument) (I3.2, `templates/include/installUtil.nsh:224`), with the same meaning as I3.6, and exit 0 only when the folder is gone, so that a later Electron installer (whose `uninstallOldVersion` runs whatever `UninstallString` names) or the next Rust installer can drive it. Check: `argv`, `runner-exit`, `runner-fs`.

**I8.2** `UninstallString` and `QuietUninstallString` written by the Rust installer keep the I4.5 shape: the first quoted string is the uninstaller path (`templates/include/installUtil.nsh:166-167`). Check: `runner-reg`.

**I8.3** With `--delete-app-data` the stock uninstaller deletes `%APPDATA%\OneLaunch` (the data folder) and `%APPDATA%\one-launch` (`templates/uninstaller.nsh:216-248`). The Rust uninstaller is built from the same template and does the same; the updater never passes the flag. Check: `static`.

### I9. Every Rust release

**I9.1** Every Rust release satisfies I1 to I8, because an Electron copy on any old version jumps straight to the latest release (U8 compares with the newest only: `electron-updater/out/providers/GitHubProvider.js:92-93,158-175`). Check: `runner-reg`, `runner-fs`, `runner-proc` on each release's CI.

## A. App obligations

**A1** `SetCurrentProcessExplicitAppUserModelID("dev.onelaunch.app")` before any window (`crates/ol-platform-win/src/own_process.rs`): the Electron app set the same id before `ready`, the shortcuts carry it (I5.2) and it is the `appId`. Check: `runner-proc`, `owner` (taskbar pin).

**A2** The exe carries its icon at resource index 0 (registry `DisplayIcon` and both shortcuts use index 0, I4.6 and I5.2: `templates/include/installer.nsh:129,197,223`) and an `asInvoker` manifest, as Electron's `electron.exe`, renamed `OneLaunch.exe` by electron-builder, did. Check: `static` (read the PE resources of the Rust exe).

**A3** The exe accepts `--data-dir=<absolute folder>` as the Electron app did; a run with it is not the installed copy for updates or autostart (R1). Check: `unit`.

**A4** The first Rust version is semver-greater than the last Electron one (U8, `electron-updater/out/AppUpdater.js:357-362`). Check: `static` (the release workflow's `cargo xtask verify-tag` compares with the latest published release).

**A5** The schema stays at `user_version` 5 for as long as a rollback to an Electron build (B1) must work, because an Electron build refuses a newer schema with `DB_TOO_NEW`; `testdata/takeover/migrations/v5.json` is the schema to keep. Check: `unit`.

**A6** The vault stays `v10` for as long: Electron writes `v10` blobs through `safeStorage` and reads no other version, with the key at `<data>\chromium\Local State` (`docs/vault-format.md`, measured; `testdata/takeover/vault/portable-v10.json`). Check: `unit` (the portable vectors), and the takeover and rollback checks on a runner, where each side reads a vault the other wrote.

## R. Rust updater

**R1** The updater runs only for a per-user install: the installed build, the default data folder, `Uninstall OneLaunch.exe` beside the exe, and `HKCU\Software\<GUID>\InstallLocation` equal to the exe's folder (`crates/ol-services/src/install.rs`, `per_user_install`); each failure has its reason (`development`, `custom-data-folder`, `not-installed`, `all-users-install`, also on a read failure). Check: `unit`.

**R2** Feed. The Electron copy's electron-updater sends, in order: `GET https://github.com/rjf2016/one-launch/releases.atom` (the feed must have an `entry`), `GET https://github.com/rjf2016/one-launch/releases/latest` with `Accept: application/json` for `tag_name` (allowPrerelease is off), then `GET https://github.com/rjf2016/one-launch/releases/download/<tag>/latest.yml`; every request carries `x-user-staging-id` (`electron-updater/out/providers/GitHubProvider.js:40-48,92-93,113-129,158-185`, `electron-updater/out/util.js:30-32`, `electron-updater/out/AppUpdater.js:380-392`). An empty Atom feed fails as "No published versions on GitHub". The Rust updater sends only the last two, with fixed `accept`, `cache-control` and `user-agent` headers and no staging id (`crates/ol-platform-api/src/update_http.rs`); a missing release reads as "no release has been published yet" (R8). Check: `static`.

**R3** `latest.yml` is read with a strict YAML subset (`crates/ol-formats/src/latest_yml.rs`; electron-updater used `js-yaml` `load`, `electron-updater/out/providers/Provider.js:91-103`), then checked in this order, the first that fails giving the reason and text shown (`verify_manifest`, `crates/ol-services/src/updates/manifest.rs`): no trusted key (`no-keys`, "this build trusts no release key"); the manifest not an object (`malformed`, "the release manifest is not an object"); `packages` present and not null (`unsupported`, "the release uses a web installer"); `files` not a list of exactly one (`unsupported`, "the release must list exactly one file"); the file entry not an object (`malformed`, "the release file entry is not an object"); `isAdminRightsRequired: true` (`unsupported`, "the release asks for administrator rights"); `version` not a plain version number (`malformed`, "the release version is not a plain version number"); `url` not a plain `.exe` name (`malformed`, "the release file is not a plain .exe name"); `sha512` not the base64 of 64 bytes (`malformed`, "the release file has no SHA-512"); `size` not plain decimal digits, any other number form included (`malformed`, "the release file has no size"); neither `signature` nor `keyId` (`unsigned`, "the release is not signed"); `signature` not the base64 of 64 bytes (`malformed`, "the release signature is malformed"); `keyId` not a plain key id (`malformed`, "the release key id is malformed"); a key id no pinned key has (`unknown-key`, "the release is signed with a key this build does not trust (<key id>)"); a signature that does not verify (`bad-signature`, "the release signature does not match"). Check: `unit`.

**R4** Payload `one-launch-update-v1\n<version>\n<url>\n<sha512>\n<size>\n`, Ed25519 over its UTF-8 bytes; key id is the first 16 hex characters of SHA-256 over the SPKI DER; the same two pinned keys as the Electron app (`crates/ol-services/src/updates/manifest.rs`, `crates/ol-services/src/updates/release_keys.rs`). Check: `unit`.

**R5** Semver greater-than only, no downgrade, no prerelease channel switch (U8); download to the same `pending\` folder (U4); SHA-512 base64 check of the whole file. Check: `unit`, `runner-fs`.

**R6** The update service (`crates/ol-services/src/updates/service.rs`): first check 15 s after start, then every 6 h, manual check, auto off cancels a background download, `ready` stops checking. Check: `unit`.

**R7** At quit, after the database has closed: nothing without a verified download; left for a restart when auto is off and no "Restart to update"; blocked after session end (`Windows is shutting down or signing out`) or an uncaught exception (`an unexpected error happened in this run`); skipped on a non-zero exit code; a synchronous SHA-512 re-hash must still match; then the detached spawn with the U2 argv. Check: `unit`, `argv`.

**R8** Update errors read as these sentences (`UpdateFailure`, `crates/ol-services/src/updates/failure.rs`): "the update server could not be reached", "no release has been published yet", "the latest release has no update manifest", "the downloaded file does not match the release", "the update server answered HTTP <code>", "the secure connection to the update server failed", "the update server redirected to an address One Launch does not ask", "the release manifest could not be read", "the update could not be saved to disk", and for a manifest without a usable version `This file could not be downloaded, or the latest version (from update server) does not have a valid semver version: "<version>"` (`undefined` when it writes none); any other error is its first line, cut to 160 characters with the last one `…`, else `unknown error`. Check: `unit`.

**R9** The release tooling writes `latest.yml` in the same shape: `version`, `files` with one `{url, sha512, size}`, `path`, `sha512`, `releaseDate`, no `stagingPercentage`, no `packages`, no `isAdminRightsRequired`; the owner's signing step appends `signature` and `keyId` (`app-builder-lib/out/publish/updateInfoBuilder.js:140-147,180-192`, `testdata/fixtures/updates/latest.yml:1-10`). Check: `static`, `unit`.

## T. Tooling

**T1** The electron-builder NSIS templates are vendored byte for byte with One Launch's include under `installer/upstream/`; app-builder-lib declares the MIT licence in its `package.json` and ships no licence file of its own, but one template header is LGPL-2.1-or-later (`include/StdUtils.nsh:1-19`), which is why that file is held back (`installer/upstream/README.md`). Check: `static`.

**T2** The effective defines are in `installer/upstream/defines.json`, derived from `app-builder-lib/out/targets/nsis/NsisTarget.js:130-302,402-511`; xtask's tests hold the Rust build's defines, commands and `makensis` arguments to it (`xtask/src/installer/script.rs`). Check: `static`, `unit`.

**T3** The build uses the legacy toolset, `makensis` from `nsis-3.0.4.1` and plug-ins from `nsis-resources-3.4.1` (`x86-unicode`), each archive pinned by checksum (`app-builder-lib/out/toolsets/windows.js:154-161`, `app-builder-lib/out/targets/nsis/NsisTarget.js:555,582-586`). `cargo xtask installer` compiles with the same pair, downloaded as `installer/tools.json` lists them; `installer/upstream/plugins.json` lists each binary's digest and licence. Check: `static`.

**T4** The plug-ins the One Launch build calls: StdUtils, UAC, nsis7z, WinShell (from `nsis-resources`) and System, nsExec, nsDialogs (from NSIS); SpiderBanner, nsisunz, INetC and EmbedHTML are only reached with one-click, zip, web or HTML-licence options this build does not set (`templates/installSection.nsh:14-33`, `templates/include/extractAppPackage.nsh:80-90`, `templates/include/installer.nsh:5-7`, `app-builder-lib/out/targets/nsis/nsisLicense.js:35-53`). Check: `static`.

**T5** Whether StdUtils' `TestParameter` matches `--flag` cannot be read from source (binary plug-in; the generated flag macros are `app-builder-lib/out/targets/nsis/nsisScriptGenerator.js:29-38`); the alternative is `${GetOptions}`, which the templates already use for `/S`, `/allusers`, `/currentuser` and `--delete-app-data` (I1.8). Check: `runner-proc`.

**T6** Each citation names a file of this repository, or a file of one of the packages at the versions under "How to read a citation". The template citations are lines of `installer/upstream/templates/`, which `installer/nsis/` equals byte for byte. Check: `static`.

## B. Rollback

**B1** There is no downgrade (`allowDowngrade` false, U8) and no staged rollout (no `stagingPercentage`, R9). Rollback is a new Electron release with a higher version (`electron-updater/out/AppUpdater.js:357-362`), whose stock installer drives the Rust uninstaller through `UninstallString` (I3, I8), and which opens the same data folder because the schema (A5) and the vault (A6) did not move. Check: `owner` (O4), `runner-exit`.

## O. What only the owner can check

**O1** The real Electron to Rust update on the owner's install: taskbar pin, shortcut icon, Run value, passwords decrypting. Check: `owner`.

**O2** SmartScreen and antivirus reaction to a new unsigned exe. Check: `owner`.

**O3** `--start-hidden` at a real logon, and shutdown with a pending update (R7). Check: `owner`.

**O4** A rollback by installing the Electron installer over Rust (B1). Check: `owner`.

**O5** An all-users install (I1.7, I3.4). Check: `owner`.

**O6** Signing and publishing (U11, R9). Check: `owner`.

**O7** Everything else runs on GitHub-hosted runners only: install the public Electron release, run the Rust installer with the exact U2 argv, assert files, registry, shortcuts and relaunch (I1 to I8). Never on the owner's PC. Check: `runner-reg`, `runner-fs`, `runner-proc`, `runner-exit`.
