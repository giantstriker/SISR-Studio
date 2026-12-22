# Third-party software and assets

SISR Studio uses **GPL-3.0-only** for the combined application and its original contributions. Upstream code and separately distributed components retain their own notices and license choices.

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
| [gamepad-hidhide](../vendor/gamepad-hidhide/) | 0.2.0 | [MIT](../Licenses/Gamepad-HidHide.txt) |
| slint | 1.19.1 | GPL-3.0-only, selected from Slint's alternatives |
| libloading | 0.8.9 | ISC |
| png | 0.18.1 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |

## Windows runtimes and drivers

- **SDL3** © 1997–2026 Sam Lantinga, [zlib license](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/LICENSE.txt). The Windows package uses identical copies named `SDL3.dll` and `StudioPads.dll` for independent engine and editor sessions. SDL includes [HIDAPI notices](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/src/hidapi/LICENSE.txt).
- **Steam and Steam Input** are supplied by Valve. The package includes Microsoft Visual C++ x64 redistributables vcruntime140.dll and vcruntime140_1.dll (14.52.37025) for SDL, subject to Microsoft's redistribution terms. These components have separate vendor terms.
- **Gamepad HidHide v2** provides optional per-controller access control. Studio statically links the vendored `gamepad_hidhide_v2` Rust client. The [notice](../Licenses/Gamepad-HidHide.txt) preserves the original copyright acknowledgements.
- **[Original HidHide](https://github.com/nefarius/HidHide)** can provide compatibility mode for one verified controller when the v2 endpoint is absent. Studio accesses an existing driver directly. The portable ZIP excludes both access drivers. The Windows installer includes the original signed HidHide 1.5.230 installer and [its notice](../tools/installer/HidHide.txt).
- **[usbip-win2](https://github.com/vadimgrn/usbip-win2) 0.9.8.1** provides the USB/IP driver for virtual output. The offline setup includes the [upstream license](../tools/installer/USBip.txt).

## Local resources

The public source tree includes the project icon. Steam controller images are loaded from the local client. Controller PNGs, UI reference captures, runtime binaries and installer packages stay outside Git. Check each vendor's terms before redistributing a binary package.
