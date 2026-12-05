# NSIS sources of the installer

What electron-builder 26.15.3 (app-builder-lib 26.15.3) compiles into `OneLaunch-<version>-setup.exe` for One Launch. The Rust installer keeps that installer's identity, so existing installs are taken over in place, and these files are what its build is checked against. Nothing here is edited.

| Path | What | Read by |
| --- | --- | --- |
| `templates/**` | 23 of the 24 files of app-builder-lib's `templates/nsis/`, byte for byte | `cargo xtask installer` and an xtask test: `installer/nsis/` must equal it byte for byte |
| `templates-held-back.json` | The one template not copied, `include/StdUtils.nsh`: its path in the package, package and version, size, SRI digest, licence and why it is held back | `cargo xtask installer`, which checks the file it fetches against the digest |
| `installer.nsh` | One Launch's include (`customInit`, `customHeader`, `customInstallMode`, `customInstall`, `customUnInstall`) | `cargo xtask installer` and an xtask test: `installer/installer.nsh` must begin with it |
| `defines.json` | The `-D` defines, `-X` commands and the full `makensis` argument list electron-builder passes, with the source line of each in app-builder-lib | the xtask tests of the generated script |
| `plugins.json` | Every plug-in and tool binary of the two NSIS bundles electron-builder uses: name, bundle, file version, SRI digest, licence, where the templates mention it | `cargo xtask installer`, which refuses `installer/tools.json` unless it names exactly these bundles |

## The defines

`defines.json` holds what app-builder-lib's `NsisTarget.js` passes for One Launch's electron-builder configuration. Values that only a build produces are placeholders:

| Placeholder | Stands for | Under the user profile |
| --- | --- | --- |
| `{project}` | the project folder the build runs in | no |
| `{dist}` | `{project}\dist` | no |
| `{templates}` | `{project}\node_modules\app-builder-lib\templates\nsis` (the `makensis` working folder) | no |
| `{icon}` | the `.ico` electron-builder converts from `build/icon.*` | yes (electron-builder's cache) |
| `{electron-builder-cache}` | `%LOCALAPPDATA%\electron-builder\Cache`, where `makensis` and the plug-ins live | yes |
| `{build-temp}` | electron-builder's temp folder, where it writes the generated language includes | yes (`%TEMP%`) |
| `{archive-sha512-hex-upper}`, `{ceil(unpacked-bytes/1024)}`, `{round(unpacked-bytes/1024)}` | the app archive's SHA-512 and the unpacked size | no |

The header electron-builder puts before `installer.nsi` (`NsisTarget.js:571-609`) is: `!include` of `include/StdUtils.nsh`, `!addincludedir` of `include`, the seven flag macros listed in `defines.json`, the `addLangs` macro (`MUI_LANGUAGE` for every bundled language, since `installerLanguages` is unset), `!addplugindir /x86-unicode` of the `nsis-resources-3.4.1` plug-ins, two generated `LangString` includes made from `templates/messages.yml` and `templates/assistedMessages.yml`, and `!addincludedir` plus `!include` of `installer.nsh`. Before `installer.nsi` itself comes the `licensePage` macro: `!insertmacro MUI_PAGE_LICENSE "{project}\build\license.txt"` (`nsisLicense.js:32-55`). Those async parts are added in the order their promises settle.

## Licences

- app-builder-lib declares `"license": "MIT"` in its `package.json`; the package ships no licence file of its own, so none is copied here.
- `include/StdUtils.nsh` carries its own header: LGPL-2.1-or-later, by LoRd_MuldeR. It is held back from `templates/` (below).
- No other template file states a licence; `include/getProcessInfo.nsh`, `include/FileAssociation.nsh` and `include/StrContains.nsh` name their authors in a header comment.
- NSIS itself (`makensis` and the stock plug-ins System, nsExec, nsDialogs and the rest) is zlib/libpng, per the `COPYING` file of the `nsis-3.0.4.1` bundle; its LZMA module is CPL-1.0, its bzip2 module the bzip2 licence.
- The `nsis-resources-3.4.1` bundle (StdUtils, UAC, nsis7z, WinShell, nsProcess, SpiderBanner, nsisunz, INetC, EmbedHTML) contains no licence file at all. StdUtils is LGPL-2.1-or-later by its header above; the others' licences are not stated in any file at hand.

No binary is vendored, because only NSIS's own files and StdUtils state a licence and the rest cannot be checked from what is here. `plugins.json` records each one, so the build fetches the same bundles by the checksums electron-builder pins and confirms every file.

## The held-back template

`include/StdUtils.nsh` (app-builder-lib 26.15.3, 16329 bytes, LGPL-2.1-or-later) is not copied: its licence header carries the plug-in author's real contact address, and it is LGPL. `templates-held-back.json` records its digest; `cargo xtask installer` takes it from the app-builder-lib 26.15.3 package that `installer/tools.json` pins, and checks it against that digest.

`templates/multiUser.nsh:4` holds `FOLDERID_UserProgramFiles`, the documented Windows known-folder id, which `xtask/secrets.allow` admits.
