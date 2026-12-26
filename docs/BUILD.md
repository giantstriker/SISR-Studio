# SISR Studio · Developer guide

[User guide](../README.md) · [简体中文](BUILD.zh-CN.md)

## Where to work

| Area | Files |
| --- | --- |
| Startup, event loop, UI checks | `src/main.rs`, `src/smoke.rs` |
| Views, commands, layout edits | `src/desktop/`, `src/profile.rs`, `src/catalog/` |
| Steam transport and layout sync | `src/steam.rs`, `src/steam/`, `src/steam_input.js` |
| Controller access and motion | `src/hid/`, `src/motion_ms/`, `Switcher/`, `GIH/` |
| Output and rumble | `src/engine.rs`, `src/rumble.rs`, `src/pads.rs`, `src/hid/motors.rs` |
| Go changes and relay helper | `relay/overlay/`, `tools/mapped-output/` |
| Installation and checks | `installer/`, `uninstaller/`, `tools/qa/` |

## Build on Windows x64

Run commands from the directory containing `Cargo.toml`. This is the Git repository root or `Source` in the standalone workspace. Keep Git metadata and use the pinned upstream trees. Make Go changes under `relay/overlay/`.

Use PowerShell 7, Git, .NET 8 SDK and the GNU x64 Rust, Go and w64devkit toolchains under `.build/tools/{rust,go,w64devkit}/bin`. Python and Pillow are used for package checks. A clean checkout needs the SDL headers, runtime DLLs and driver installers. The public repository omits machine-specific caches and runtime packages. Run the submodule command on a fresh clone only.

~~~powershell
git submodule update --init --depth 1 upstream/SISR/deps/SDL
pwsh -File ./tools/verify-upstream.ps1
pwsh -File ./tools/fetch-runtime.ps1 -Drivers
pwsh -File ./relay/build-engine.ps1 -Online -StageOnly
pwsh -File ./tools/mapped-output/build.ps1
pwsh -File ./build-rust.ps1 -Online -Tests
~~~

The engine staging step produces `.build/rust-ui/go/sisrcore.dll`. Compare its SHA-256 with `CORE` in `src/engine.rs` before publishing. Investigate differences before changing the pin. For offline builds with populated caches, omit `-Online`. To inspect layouts in a build containing the CLI, run `.\sisr.exe status` or `.\sisr.exe layout .\templates\gamepad.vdf`.

## Package and verify

1. Prepare the pinned engine, both runtime helpers and driver packages. Check the names in `verify-release.ps1`. Run `pwsh -File ./build-rust.ps1 -Tests -Publish` to stage Rust output in `releases/rust`.
2. Extract a clean matching portable ZIP into `dist/SISR-Studio-Portable/`. The packaging script includes this entire directory. Keep personal layouts, backups and logs out of it.
3. Open `Packaging` at the repository root or beside `Source`. **Build.cmd** runs the Rust build and tests, updates the existing package file list and builds both archives. **Repack.cmd** reuses the staged program. Both overwrite matching files in `Release`.
4. Run `python tools/qa/verify-portable.py` from the project root. Test physical input, mode changes and rumble separately. Export maintained source files with `python tools/source_snapshot.py outputs/SISR-source.zip` using a new filename.

<a id="notices"></a>
## Third-party software and assets

SISR Studio uses **GPL-3.0-only** for the combined application and its original contributions. Upstream code and separately distributed components retain their own notices and license choices.

### Embedded engine

Copyright © 2025–2026 Peter Repukat. Both upstream projects specify **GPL-3.0-or-later** in their READMEs. The [engine build](../relay/build-engine.ps1) combines the unmodified upstream snapshots with [Studio overlays](../relay/overlay/) into `sisrcore.dll`.

| Project | Source baseline | Local notices |
| --- | --- | --- |
| [SISR](../upstream/SISR/) | main · 1bf4c6f | [README](../upstream/SISR/README.md) · [GPL text](../upstream/SISR/LICENSE.txt) |
| [VIIPER](../upstream/VIIPER/) | v0.9.0 · `ef817d5` | [README](../upstream/VIIPER/README.md) · [GPL text](../upstream/VIIPER/LICENSE.txt) |

VIIPER's [MIT template](../upstream/VIIPER/internal/codegen/common/license.go) covers generated client libraries. Studio embeds the server implementation.

The [Go workspace](../upstream/go.work) selects both local modules. Their manifests list [SISR dependencies](../upstream/SISR/go.mod) and [VIIPER dependencies](../upstream/VIIPER/go.mod). The [VIIPER dependency notices](../Licenses/viiper-licenses.txt) cover the upstream release.

### Rust editor

Direct dependencies from [Cargo.toml](../Cargo.toml) and [Cargo.lock](../Cargo.lock) are listed below. The lockfile also records transitive dependencies.

| Crate | Locked version | License |
| --- | --- | --- |
| slint | 1.19.1 | GPL-3.0-only, selected from Slint's alternatives |
| libloading | 0.8.9 | ISC |
| png | 0.18.1 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |

### Windows runtimes and drivers

- **SDL3** © 1997–2026 Sam Lantinga, [zlib license](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/LICENSE.txt). The Windows package uses identical copies named `SDL3.dll` and `StudioPads.dll` for independent engine and editor sessions. SDL includes [HIDAPI notices](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/src/hidapi/LICENSE.txt).
- **Steam and Steam Input** are supplied by Valve. The package includes Microsoft Visual C++ x64 redistributables vcruntime140.dll and vcruntime140_1.dll (14.52.37025) for SDL, subject to Microsoft's redistribution terms. These components have separate vendor terms.
- **[usbip-win2](https://github.com/vadimgrn/usbip-win2) 0.9.8.1** provides the USB/IP driver for virtual output. The offline setup includes the [upstream license](../tools/installer/USBip.txt).
- **HidHide** is an optional controller filter. See the [component notices](../Licenses/).

### Local resources

The public source tree includes the project icon. Steam controller images are loaded from the local client. Controller PNGs, UI reference captures, runtime binaries and installer packages stay outside Git. Check each vendor's terms before redistributing a binary package.
