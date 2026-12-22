# Third-party software and assets

Steam Input Studio Rust uses **GPL-3.0-only** for the combined application and its original contributions. Upstream code and separately distributed components retain their own notices and license choices.

## Embedded engine

Copyright © 2025–2026 Peter Repukat. Both upstream projects specify **GPL-3.0-or-later** in their READMEs. The [engine build](../relay/build-engine.ps1) combines the unmodified upstream snapshots with [Studio overlays](../relay/overlay/) into `sisrcore.dll`.

| Project | Source baseline | Local notices |
| --- | --- | --- |
| [SISR](../upstream/SISR/) | main · 1bf4c6f | [README](../upstream/SISR/README.md) · [GPL text](../upstream/SISR/LICENSE.txt) |
| [VIIPER](../upstream/VIIPER/) | v0.9.0 · `ef817d5` | [README](../upstream/VIIPER/README.md) · [GPL text](../upstream/VIIPER/LICENSE.txt) |

See the [source history](upstream.md) for local changes. VIIPER's [MIT template](../upstream/VIIPER/internal/codegen/common/license.go) covers generated client libraries. Studio embeds the server implementation.

The [Go workspace](../upstream/go.work) selects both local modules. Their manifests list [SISR dependencies](../upstream/SISR/go.mod) and [VIIPER dependencies](../upstream/VIIPER/go.mod). The [VIIPER dependency notices](../Licenses/viiper-licenses.txt) cover the upstream release.

## Rust editor

Direct dependencies from [Cargo.toml](../Cargo.toml) and [Cargo.lock](../Cargo.lock) are listed below. The lockfile also records transitive dependencies.

| Crate | Locked version | License |
| --- | --- | --- |
| slint | 1.19.1 | GPL-3.0-only, selected from Slint's alternatives |
| libloading | 0.8.9 | ISC |
| png | 0.18.1 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |

## Windows runtimes and drivers

- **SDL3** © 1997–2026 Sam Lantinga, [zlib license](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/LICENSE.txt). The Windows package uses identical copies named `SDL3.dll` and `StudioPads.dll` for independent engine and editor sessions. SDL includes [HIDAPI notices](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/src/hidapi/LICENSE.txt).
- **Steam and Steam Input** are supplied by Valve. The Windows SDL build uses the Microsoft Visual C++ x64 runtime. These components have separate vendor terms.
- **HidHide 1.5.230** controls physical device visibility. See the [MIT notice](../Licenses/HidHide.txt).
- **[usbip-win2](https://github.com/vadimgrn/usbip-win2) 0.9.8.1** provides the USB/IP driver for virtual output. The local notices do not identify the installer’s redistribution terms.

## Local resources

The public source tree includes the project icon. Steam controller images are loaded from the local client. Controller PNGs, UI reference captures, runtime binaries and installer packages stay outside Git. Check each vendor's terms before redistributing a binary package.
