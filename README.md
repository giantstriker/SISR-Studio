# SISR Studio GIH

[Development goals and rejected approaches (中文)](docs/DEVELOPMENT.zh-CN.md)

[0.1.1 Alpha release notes](docs/releases/v0.1.1-alpha.md)

**English** · [简体中文](README.zh-CN.md) · [中文使用指南](docs/user-guide.md)

SISR Studio is a Windows x64 editor for Steam Input layouts and an unofficial enhanced fork of [Alia5/SISR](https://github.com/Alia5/SISR). Use it to edit a Steam game’s layout or send mapped controller input to an application launched outside Steam.

[User guide](docs/user-guide.en.md) · [Build from source](docs/BUILD.md) · [Upstream changes](docs/upstream.md) · [GPL-3.0](LICENSE)

## Choose a mode

| Mode | Layout target | Controller output |
| --- | --- | --- |
| Game | The running Steam game you select | Steam Input handles the physical controller. Studio leaves its virtual relay off. |
| Global | The SISR Studio shortcut in Steam | The relay presents one virtual controller in Xbox, PS or NS mode. |

For global use, add Studio to Steam once as a non-Steam game, enable Steam Input for the shortcut and launch Studio from your library. External games can launch normally. A game must support the selected input and may impose its own device restrictions.

## How the components work together

| Component | Role |
| --- | --- |
| [Upstream SISR](upstream/SISR/) · v0.6.2 | Steam Input System Redirector reads the controller state produced by Steam Input and forwards it to VIIPER. The standalone upstream project also supports forwarding over a network, including keyboard and mouse input. |
| [Upstream VIIPER](upstream/VIIPER/) · v0.9.0 | Implements the virtual USB devices, including all five controller models listed below. It supplies the USB descriptors, input reports and host feedback handling. Windows connects to the virtual device through the USB/IP driver. |
| [Studio engine changes](relay/overlay/) | Build SISR and VIIPER into `Engine/sisrcore.dll`. The two components exchange data in memory. USB/IP still uses a local loopback connection. Studio checks the physical controller pairing, switches one virtual output at a time and passes motor and adaptive trigger feedback to the app. |
| [Studio desktop app](src/) | The Rust and Slint app edits Steam layouts, manages backups and controller access, displays input and output, and controls the embedded engine. Steam Input executes the bindings. |

This Windows build runs locally. It does not expose upstream network forwarding or keyboard and mouse capture as sources for a virtual gamepad. You can still assign keyboard and mouse commands to controller buttons in Steam Input.

## Studio features

- **Edit Steam Input layouts** by selecting a controller button, a stick direction or a mapped command. Open Steam’s native editor for advanced layouts.
- **Work with action sets** using named sets, paired press and release switches, cursor-based selection and Steam’s native tools for action layers.
- **Edit macros** with draggable press, release and delay blocks. The editor translates the timeline to Steam Input activator timings.
- **Tune rumble** in Controller vibration (手柄振动). Adjust left and right motor strength independently from 0% to 200%. Both modes support optional cues for action set changes and mapped button presses. Global mode also relays game rumble. In game mode, the game and Steam control native rumble.
- **Inspect and protect your work** with physical-input highlights, VDF backups, undo and redo, and conflict checks when Steam also edits a file.

For adaptive triggers, select DualSense or DualSense Edge output in Global mode, enable game vibration and connect one identifiable physical DualSense or Edge. The game must send trigger effects. The motor sliders control rumble independently of trigger resistance. The virtual device supports standard and enhanced HID rumble. It has no USB audio endpoint for high-definition haptic waveforms.

## Controller requirements

Global output requires a verified physical gamepad interface and a matching Steam Input connection. Keyboard capture in the editor selects a keyboard output for a controller button. It cannot drive a virtual controller. The relay stops forwarding when it loses the physical device or its Steam pairing. Anonymous XInput devices and ambiguous pairings may be rejected. This policy only governs this application and cannot attest to a device's firmware or control other software.

Global mode supports Xbox 360, DualShock 4, DualSense, DualSense Edge and Switch 2 Pro. Use the arrow next to PS to override automatic detection. Game mode uses the physical controller. DualSense and Edge use Steam’s `controller_ps5` type.

The physical and virtual controllers can have different Steam layouts. An app that reads the virtual device directly can see the forwarded state before Steam applies a second mapping. Check the result in the target app, even after Steam accepts a layout.

## Getting started

For the GIH build, follow the [Windows build guide](docs/BUILD.md). For a portable build, extract the entire package and run `SISR Studio.exe` with its adjacent runtime folders. Local builds place the executable in `releases/rust`. Open [the demo profile](examples/demo.vdf) to try the editor without editing a live Steam layout.

The Windows application runs without .NET. Steam Input is needed for live mapping. Virtual controller output uses the USB/IP driver. New installations can add **SISR Studio** to Steam. Existing shortcuts retain their name and AppID to keep the associated Steam layout directory.

GIH is an experimental HID filter for one wired DualShock 4 (USB 054C:09CC). The portable package and installer exclude the driver. Without a separately installed, compatible driver, physical input remains unrestricted.

Start Steam, connect the controller and enable GIH in **Controller access**. Approve the management prompt and verify that the panel reports an active session. GIH grants input reads to the selected Studio and Steam processes during the session. Steam Input performs mapping and VIIPER provides virtual output. This filter does not conceal the device identity.

Stop the session before unplugging or closing Studio. The driver releases the restriction if renewals stop for three seconds. Check the panel after a restart or reconnection. Test the game and a separate reader before relying on isolation.

Changing the active Steam shortcut or saving a live layout affects your Steam account's local configuration. Back up layouts before testing and avoid editing the same VDF in two programs at once. Compatibility depends on each game and its input rules.

## Single-file layouts and backups

Each layout uses one VDF. The picker lists all valid layouts for the current target. Selecting a layout or switching controllers updates Steam’s `controller_type` in that file while preserving its name and bindings. Existing files with suffixes such as `__Xbox`, `__PS` and `__NS` remain independent. Saving or deleting affects only the selected file. External imports are adapted in the destination folder, leaving the source intact.

New manual and deletion snapshots group layouts by game name and omit empty folders. The manifest links each folder to its Steam destination. Older snapshots remain readable. In **配置备份**, choose a destination game on the left, then select a snapshot, a source game and a VDF on the right. **复制到左侧** copies the selected layout into the current folder as a new VDF. Name conflicts get a number. **还原全部** restores the entire snapshot across games.

The Backups page shows manual backups and deleted layouts in separate panels. The retention count in App settings applies to each panel independently. For example, a limit of 30 keeps up to 30 manual snapshots and 30 deletion snapshots. Older snapshots move to `Archive`. Originals in `NonStandard` count toward neither limit.

## How the fork is organized

| Location | Purpose |
| --- | --- |
| [src](src/) | Rust application, Slint interface, VDF editor and device handling |
| [GIH](GIH/) | Experimental Windows HID filter and policy tests. |
| [upstream/SISR](upstream/SISR/) | Complete, unmodified SISR source snapshot |
| [upstream/VIIPER](upstream/VIIPER/) | Complete, unmodified VIIPER source snapshot |
| [relay/overlay](relay/overlay/) | Studio-specific Go replacements, additions and build resources |
| [relay/build-engine.ps1](relay/build-engine.ps1) | Build-time overlay, native tests and shared library build |
| [tools](tools/) | Source integrity, runtime preparation and package checks |

The history continues from SISR's main branch. A build exports the pinned Git trees to a staging directory, then Go selects the Studio files with `-overlay` and `-tags=studio`. The [integrity check](tools/verify-upstream.ps1) runs before and after the engine build. Changes for this fork belong outside the two upstream directories.

## License and credits

Studio contributions and the combined application use the [GNU General Public License version 3](LICENSE) (`GPL-3.0-only`). SISR and VIIPER are copyright © 2025–2026 Peter Repukat and retain their upstream GPL-3.0-or-later notices. See [third-party software](docs/THIRD-PARTY.md) for separate licenses.

This community fork is maintained independently of Alia5 and Valve.
