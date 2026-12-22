# SISR Studio

**English** · [简体中文](README.zh-CN.md) · [中文使用指南](docs/user-guide.md)

SISR Studio is a Windows x64 editor for Steam Input layouts and an unofficial enhanced fork of [Alia5/SISR](https://github.com/Alia5/SISR). Use it to edit a Steam game’s layout or send mapped controller input to an application launched outside Steam.

[User guide](docs/user-guide.en.md) · [Build from source](docs/BUILD.md) · [Upstream changes](docs/upstream.md) · [GPL-3.0](LICENSE)

## Choose a mode

| Mode | Layout target | Controller output |
| --- | --- | --- |
| Game | The running Steam game you select | Steam Input handles the physical controller. Studio leaves its virtual relay off. |
| Global | The SISR Studio shortcut in Steam | The relay presents one virtual controller in Xbox, PS or NS mode. |

For global use, add Studio to Steam once as a non-Steam game, enable Steam Input for the shortcut and launch Studio from your library. External games can launch normally. A game must support the selected input and may impose its own device restrictions.

## What it does

- **Edit Steam Input layouts** by selecting a controller button, a stick direction or a mapped command. Open Steam’s native editor for advanced layouts.
- **Work with action sets** using named sets, paired press and release switches, cursor-based selection and Steam’s native tools for action layers.
- **Edit macros** with draggable press, release and delay blocks. The editor translates the timeline to Steam Input activator timings.
- **Tune rumble** in Application Settings → Vibration Settings (应用设置 → 振动设置). Adjust left and right motor strength independently from 0% to 200%. Both modes support optional cues for action set changes and mapped button presses. Global mode also relays game rumble. In game mode, the game and Steam control native rumble.
- **Inspect and protect your work** with physical-input highlights, VDF backups, undo and redo, and conflict checks when Steam also edits a file.

## Controller requirements

Global output requires a verified physical gamepad interface and a matching Steam Input connection. Keyboard capture in the editor selects a keyboard output for a controller button. It cannot drive a virtual controller. The relay stops forwarding when it loses the physical device or its Steam pairing. Anonymous XInput devices and ambiguous pairings may be rejected. This policy only governs this application and cannot attest to a device's firmware or control other software.

## Getting started

This repository distributes source code. Follow the [Windows build guide](docs/BUILD.md) to create a local build. Run `releases/rust/SISR Studio.exe` with its adjacent runtime folders. You can open [the demo profile](examples/demo.vdf) to try the editor without editing a live Steam layout.

The Windows application runs without .NET. Steam Input is needed for live mapping. Virtual controller output uses the USB/IP driver. New installations can add **SISR Studio** to Steam. Existing shortcuts retain their name and AppID to keep the associated Steam layout directory.

**Physical controller access is optional.** Studio checks for Gamepad HidHide v2 first. Only when that control endpoint is absent does Studio look for an existing installation of the original HidHide driver. Permission, busy and protocol errors on v2 stop the operation. The portable ZIP includes neither access driver. The offline Windows installer includes the signed original HidHide installer and skips it when HidHide or GamepadHidHide is already registered. Layout editing and USB/IP output work independently of this feature. See [offline setup](tools/installer/README.md).

Select a verified physical controller and explicitly enable access restrictions. Detection alone leaves driver settings unchanged. A program that already opened the controller may need to be restarted.

| Driver | Controller access |
| --- | --- |
| Gamepad HidHide v2 | Each selected pad has its own application list. You can pause a rule while retaining ownership. Unplugging the pad or closing its final control handle releases that rule. |
| Original HidHide in compatibility mode | One verified pad at a time. Studio requires empty device and application lists before changing global settings, including inverted mode. Use **Restore original settings** to end the restriction. Pause is unavailable. |

In compatibility mode, an interrupted session can leave a recovery record in `Data/controller-compat-v1.bin`. Review the pending recovery in the controller access panel and explicitly request restoration. Studio refuses to overwrite conflicting changes.

Changing the active Steam shortcut or saving a live layout affects your Steam account's local configuration. Back up layouts before testing and avoid editing the same VDF in two programs at once. Compatibility depends on each game and its input rules.

## Normalize controller layouts

After adding layouts in Steam, choose **配置备份 → 规范化** (Backups → Normalize) to run the startup check again. It scans the active Steam account's game folders and current Studio shortcut folder. Desktop layouts, existing backup snapshots and other accounts stay unchanged.

Studio creates missing `__Xbox.vdf`, `__PS4.vdf` and `__NS.vdf` variants. If an incoming layout conflicts with an existing group, Studio numbers the new group, for example `Practice (2)__PS4.vdf`. It preserves existing files and archives the original VDF under `NonStandard` in the backup directory after verification.

## How the fork is organized

| Location | Purpose |
| --- | --- |
| [src](src/) | Rust application, Slint interface, VDF editor and device handling |
| [vendor/gamepad-hidhide](vendor/gamepad-hidhide/) | Statically linked Rust client for per-controller access rules |
| [upstream/SISR](upstream/SISR/) | Complete, unmodified SISR source snapshot |
| [upstream/VIIPER](upstream/VIIPER/) | Complete, unmodified VIIPER source snapshot |
| [relay/overlay](relay/overlay/) | Studio-specific Go replacements, additions and build resources |
| [relay/build-engine.ps1](relay/build-engine.ps1) | Build-time overlay, native tests and shared library build |
| [tools](tools/) | Source integrity, runtime preparation and package checks |

The history continues from SISR's main branch. A build exports the pinned Git trees to a staging directory, then Go selects the Studio files with `-overlay` and `-tags=studio`. The [integrity check](tools/verify-upstream.ps1) runs before and after the engine build. Changes for this fork belong outside the two upstream directories.

## License and credits

Studio contributions and the combined application use the [GNU General Public License version 3](LICENSE) (`GPL-3.0-only`). SISR and VIIPER are copyright © 2025–2026 Peter Repukat and retain their upstream GPL-3.0-or-later notices. See [third-party software](docs/THIRD-PARTY.md) for separate licenses.

This community fork is maintained independently of Alia5 and Valve.
