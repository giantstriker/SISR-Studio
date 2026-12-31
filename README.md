# SISR Studio

[简体中文](README.zh-CN.md) · **[Download for Windows x64](https://github.com/giantstriker/SISR-Studio/releases/latest)** · [User guide](docs/USER-GUIDE.md) · [Original SISR project](https://github.com/Alia5/SISR)

SISR Studio is an unofficial Windows fork of [SISR (Steam Input System Redirector)](https://github.com/Alia5/SISR). It lets you edit Steam Input layouts on a controller diagram and route mapped gamepad input to a virtual controller that games and applications outside Steam can use.

For example, suppose you have a DualShock 4 and a game that only recognizes Xbox controllers. In global mode, choose **Xbox 360** output for the buttons and sticks. You can also bind the touchpad to the map shortcut and hold LT to aim with the gyro as a mouse. Those last two bindings depend on the game accepting keyboard and mouse input alongside a controller.

## Which mode should I use?

| What you want to do | Mode | How it works |
| --- | --- | --- |
| Change controls for a game launched through Steam | **Steam game mode** | Edit that game's Steam Input layout. Steam applies it to the game. |
| Play a game from another launcher, present a specific controller model, or control desktop apps | **Global mode** | Keep Steam and Studio running. Steam Input processes the layout. SISR sends gamepad output to VIIPER, which creates a virtual controller in Windows. Steam Input handles keyboard and mouse bindings directly. |

Virtual output models include **Xbox 360, DualShock 4, DualSense, DualSense Edge, Switch Pro and Switch 2 Pro**. These are the devices a game sees. Recognition, motion input and rumble depend on the game and the hardware involved.

## What can I do with Studio?

| Feature | Example |
| --- | --- |
| Layout editing | Select a button, stick, trigger or trackpad on the diagram and edit its bindings in the sidebar. Save a local VDF file or apply the layout to Steam. |
| Multiple actions per button | Assign separate commands to a press, long press, double tap or chord. Sequence inputs and delays with macros, or pick actions from a virtual menu. |
| Mode shifts and action sets | Hold a button to turn a stick into a mouse, then release it to restore the stick. Use separate action sets to change several controls at once when switching between walking and driving. |
| Stick and motion tuning | Adjust dead zones, anti-dead zones, response curves and trigger thresholds. On controllers with motion sensors, configure gyro aiming independently for normal and shifted modes. |
| Controller and game selection | Choose the physical controller Studio maps when several are connected. Associate layouts with games and press **Ctrl + Alt + M** to open the in-game overlay when enabled. |
| Diagnostics | Inspect trigger travel, stick coordinates and report rates. Test each rumble motor and compare available motion data from the physical, relay and virtual controllers. |
| Backups | Save a snapshot of a working layout before experimenting and restore it from history later. |

### Gyro aiming or motion passthrough?

- **Gyro as mouse** converts rotation into mouse movement through Steam Input. This works even with virtual Xbox 360 output if the game accepts mouse input.
- **Motion passthrough** sends gyroscope and accelerometer data to a supported virtual PlayStation or Switch controller. The physical device must supply valid sensor data and forwarding must be enabled. Virtual Xbox 360 controllers have no motion channel.

## Getting started

1. [Download the latest release](https://github.com/giantstriker/SISR-Studio/releases/latest). Run **Setup** or fully extract **Portable**. Both editions require USB/IP for virtual controller output in global mode.
2. Add `SISR Studio.exe` to your Steam library as a non-Steam game. Enable Steam Input for it, leave launch options empty and launch Studio from the library.
3. Check dependencies in Components. To apply layouts directly, enable Steam layout sync. This enables local Steam debugging. If prompted, restart Steam and reopen Studio.
4. Choose a mode and layout. Close Steam's own controller layout editor before pressing **Ctrl + S** to apply changes. If a mapping interferes with desktop controls, the default shortcut to pause or resume it is **Ctrl + Alt + F10**.

See the [user guide](docs/USER-GUIDE.md) for detailed instructions.

## Compatibility and limitations

- **Duplicate input** can occur when a game reads both the physical and virtual controllers. If a button fires twice, try HidHide in Controller Access. GIH is available for supported wired devices only. Custom MS motion curves require a hiding mode.
- **Original Steam Controller** supports a direct connection. To prevent duplicate desktop actions, Studio backs up the existing desktop layout and selects a blank one for that controller. The selection persists after exit. You can switch back in Steam.
- **Second-generation Steam Controller** support is limited to [offline VDF inspection for developers](docs/TRITON.md). Hardware support is not yet available.
- **Report rates** count reports received or submitted at each stage. They do not measure USB hardware polling frequency. A dash means the channel is inactive or no data is available.

## Acknowledgements

Special thanks to **[Peter Repukat (Alia5)](https://github.com/Alia5)** and the contributors to the [original SISR project](https://github.com/Alia5/SISR). SISR makes it possible to keep using Steam Input layouts and bindings while making the resulting gamepad input available to other applications on the system. We are grateful that the authors shared this work as open source.

We also thank [VIIPER](https://github.com/Alia5/VIIPER) for providing virtual controller emulation. Studio builds on these projects with a graphical Windows layout editor, controller access management, input and motion diagnostics, configuration backups and installation tools. This fork is maintained independently. Please report Studio issues in [this repository](https://github.com/giantstriker/SISR-Studio/issues).

[GPL-3.0-only](LICENSE) · [Project and upstream credits](Licenses/Studio.txt) · [Third-party licenses](Licenses/)
