# GPUI

The UI is built on GPUI, taken from crates.io as `gpui-pre`, with GPUI Kit for text input.

## Writing GPUI code

Do not write GPUI code from memory: its API changes between versions. Copy from code in this repository that already compiles against the pin, or read the pinned source in the cargo registry (`gpui-pre-0.3.12`, `gpui-base-0.9.1` and their siblings under `~/.cargo/registry/src/`) and name the file you took the pattern from.

Only `ol-ui-kit`, `ol-ui`, `ol-automation` and `ol-app` may depend on GPUI. `cargo xtask check` fails when any other crate reaches a `gpui` package (see `architecture.md`).

## The pins

| What | Pin |
| --- | --- |
| `gpui-pre` | `=0.3.12`, a snapshot of Zed at commit `d2a4fb6ded7c470be25d1541281da3882495b65b` |
| `gpui-pre-platform` | `=0.3.12` |
| `gpui-kit` | `=0.9.1`, default features off; it requires `gpui-pre` `=0.3.12` exactly |
| Rust | 1.100.0 (`rust-toolchain.toml`, with `clippy` and `rustfmt`) |

## Why crates.io and not a git rev

- Git sources are banned, and both `deny.toml` and `cargo xtask check` enforce it.
- `gpui-kit` requires `gpui-pre` by exact version. A `gpui` from git would be a second lineage in the same build, and the two do not share traits.
- A crates.io version is immutable and `Cargo.lock` records its checksum.

`gpui-pre` is published by the GPUI Kit maintainer, not by Zed. Its manifest names `zed-industries/zed` as the repository, but nothing proves the tarball equals Zed's tree at that commit. The exact pin and the lockfile checksum mean the code cannot change under us. If the crates ever disappear or need a patch, vendor the pinned crates.

## Names

- The package `gpui-pre` builds a library named `gpui`, and `gpui-pre-platform` one named `gpui_platform`. `[workspace.dependencies]` uses those two names as keys, as GPUI Kit does, because GPUI's macros expand to paths under `gpui::`.
- `gpui-kit` is a facade over three layers: `gpui-pre`; `gpui-base`, the unstyled layer, always on; and `gpui-component` with `gpui-kit-assets`, the styled layer, behind the default features `component` and `assets`.

## Features

| Crate | Features | Why |
| --- | --- | --- |
| `gpui-pre` | default (`font-kit`, `wayland`, `x11`, `windows-manifest`) | `gpui-kit` turns the defaults on whatever we ask for, and `gpui-pre-platform` turns `windows-manifest` on for Windows |
| `gpui-pre-platform` | default | |
| `gpui-kit` | none | `gpui-base` holds what the app takes from Kit: the text input (`gpui_kit::base::input`). The styled layer is not used |

Not turned on: `gpui-kit`'s `component`, and `gpui-pre`'s `test-support` (which `#[gpui::test]` and `TestAppContext` need). Each adds packages to the lockfile.

Never to be turned on: `gpui-pre` feature `screen-capture`. It builds `zed-scap`, which depends on `sysinfo`, a banned crate.

## The Rust version

`gpui-pre` and `gpui-kit` declare no `rust-version`. The pin is 1.100.0. The lowest Rust that builds the pair is not known.

## Where GPUI meets the ban list

`deny.toml` checks the graph that builds for `x86_64-pc-windows-msvc`. Two banned crates are in it through GPUI, and each is allowed under the crates that bring it and nowhere else:

| Crate | Brought by | What it does there |
| --- | --- | --- |
| `chrono` | `gpui-pre`, `gpui-pre-scheduler`, `gpui-base` | Their own date handling. Our crates use `time` |
| `winreg` | `embed-resource`, a build dependency of `gpui-pre` | The build script reads the Windows SDK's path from `HKLM` to find the resource compiler. It runs at build time and is not linked into the app |

Two more are named in `Cargo.lock` and are not part of the Windows build: `sysinfo`, under `zed-scap`, which `gpui-pre` takes only with its feature `screen-capture`; and `tokio`, under `wasm-bindgen-futures`, for the web target. `cargo deny` passes them because they are not in the graph it checks, and fails as soon as a member depends on one or turns `screen-capture` on.

## Licences

The GPUI crates are Apache-2.0. `deny.toml` accepts Apache-2.0 and MIT, and six more licences for crates in the Windows build that offer neither:

| Licence | Crates | Through |
| --- | --- | --- |
| BSD-3-Clause | `ed25519-dalek`, `curve25519-dalek`, `subtle` | `ed25519-dalek`; `subtle` also under `ureq`'s rustls |
| BSD-3-Clause | `exr`, `lebe`, `instant`, `sha1_smol`, `tiny-skia`, `tiny-skia-path` | GPUI: its `image` features, `gpui-base`, its `uuid` features, `resvg` |
| BSD-2-Clause | `arrayref` | GPUI, under `tiny-skia` |
| ISC | `ring` (Apache-2.0 AND ISC), `rustls-webpki`, `untrusted` | `ureq` on rustls |
| CDLA-Permissive-2.0 | `webpki-roots`, the root certificates | `ureq` on rustls |
| Zlib | `foldhash` | `hashbrown`, under `serde_json` with `preserve_order`, `rusqlite` and GPUI |
| Zlib | `slotmap` | GPUI |
| Unicode-3.0 | the `icu_*` crates and their helpers (`litemap`, `potential_utf`, `tinystr`, `writeable`, `yoke`, `zerofrom`, `zerotrie`, `zerovec`), `unicode-properties` | GPUI |
| Unicode-3.0 | `unicode-ident` ((MIT OR Apache-2.0) AND Unicode-3.0) | every proc macro, `serde`'s and `thiserror`'s included |

`cargo deny` checks every licence on every run, so this table can fall behind the lockfile; `deny.toml` is the record.

## Moving the pin

Change the three versions in `Cargo.toml` together, regenerate `Cargo.lock`, then run:

```
cargo metadata --locked --format-version 1
cargo build --locked -p ol-ui-kit
cargo deny check
cargo xtask check
```

`gpui-kit`'s dependency list on crates.io says which `gpui-pre` it needs.
