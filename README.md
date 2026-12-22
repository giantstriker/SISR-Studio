# Steam Input Studio Rust

[SISR-Studio](https://github.com/giantstriker/SISR-Studio) is the source repository for **Steam Input Studio Rust**, an unofficial enhanced fork of [Alia5/SISR](https://github.com/Alia5/SISR) for Windows x64. It pairs a native Rust and Slint layout editor with SISR and VIIPER running inside the application.

[中文使用指南](docs/user-guide.md) · [Build from source](docs/BUILD.md) · [Upstream source and changes](docs/upstream.md) · [GPL-3.0](LICENSE)

## What it does

- **Edit Steam Input layouts** by selecting a controller button, a stick direction or a mapped command. Switch between the compact controller view and detailed binding settings.
- **Work with action sets** using named sets, paired press and release switches, cursor-based selection and separate advanced layer controls.
- **Edit macros** with draggable press, release and delay blocks. The editor translates the timeline to Steam Input activator timings.
- **Choose the active layout** in game mode or use the Studio shortcut for global output. Output options include Xbox, PlayStation and Switch profiles.
- **Inspect and protect your work** with physical-input highlights, VDF backups, undo and redo, and conflict checks when Steam also edits a file.

## Input policy

Global output requires a verified physical gamepad interface and a matching Steam Input connection. Keyboard capture in the editor selects a keyboard output for a controller button. It cannot drive a virtual controller. The relay stops forwarding when it loses the physical device or its Steam pairing. Anonymous XInput devices and ambiguous pairings may be rejected. This policy only governs this application and cannot attest to a device's firmware or control other software.

## Getting started

This repository distributes source code. Follow the [Windows build guide](docs/BUILD.md) to create a local build. Run `releases/rust/SteamInputStudio.exe` with its adjacent runtime folders. You can open [the demo profile](examples/demo.vdf) to try the editor without editing a live Steam layout.

The Windows application runs without .NET. Steam Input is needed for live mapping. Virtual controller output uses the USB/IP driver. HidHide is optional for physical controller visibility. The application keeps the existing **SteamInput Studio** shortcut name for compatibility with previously saved layouts.

Changing the active Steam shortcut or saving a live layout affects your Steam account's local configuration. Back up layouts before testing and avoid editing the same VDF in two programs at once. Compatibility depends on each game and its input rules.

## How the fork is organized

| Location | Purpose |
| --- | --- |
| [src](src/) | Rust application, Slint interface, VDF editor and device handling |
| [upstream/SISR](upstream/SISR/) | Complete, unmodified SISR source snapshot |
| [upstream/VIIPER](upstream/VIIPER/) | Complete, unmodified VIIPER source snapshot |
| [relay/overlay](relay/overlay/) | Studio-specific Go replacements, additions and build resources |
| [relay/build-engine.ps1](relay/build-engine.ps1) | Build-time overlay, native tests and shared library build |
| [tools](tools/) | Source integrity, runtime preparation and package checks |

The history continues from SISR's main branch. A build exports the pinned Git trees to a staging directory, then Go selects the Studio files with `-overlay` and `-tags=studio`. The [integrity check](tools/verify-upstream.ps1) runs before and after the engine build. Changes for this fork belong outside the two upstream directories.

## License and credits

Studio contributions and the combined application use the [GNU General Public License version 3](LICENSE) (`GPL-3.0-only`). SISR and VIIPER are copyright © 2025–2026 Peter Repukat and retain their upstream GPL-3.0-or-later notices. See [third-party software](docs/THIRD-PARTY.md) for separate licenses.

This community fork is maintained independently of Alia5 and Valve.
