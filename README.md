# SISR Studio

[简体中文](README.zh-CN.md) · [Download for Windows x64](https://github.com/giantstriker/SISR-Studio/releases/latest) · [Developer guide](docs/BUILD.md)

SISR Studio edits Steam Input layouts and routes controller input to games and desktop applications. It is an unofficial fork of [SISR](https://github.com/Alia5/SISR) using [VIIPER](https://github.com/Alia5/VIIPER) for virtual USB controllers.

## Start here

1. Back up existing layouts before upgrading. Run the **Setup** installer or extract the entire **Portable** ZIP to a writable folder. Keep the engine, helpers and drivers together. Check the download against `SHA256.txt`.
2. Start Steam and connect one controller. For Global mode, check that SISR Studio appears in your library. Restart Steam after adding the shortcut, then launch Studio from the library.
3. Choose a mode. In **Button Mapping**, select a layout and an action set. Map one button, apply the layout and check the result before adding sequences, stick curves or gyro settings.

| Mode | When to use it | What to select |
| --- | --- | --- |
| Game | Edit the Steam Input layout of a running Steam game | Select the game. Steam handles its input. |
| Global | Send a virtual controller to another application | Select Xbox 360, DualShock 4, DualSense, DualSense Edge, Switch Pro or Switch 2 Pro. |

## Check input and vibration

- **No input in one game.** Start with Xbox 360. If Windows sees the controller but the game ignores it, check which controller types the game accepts. Some games enumerate devices only at launch.
- **Double input.** In Controller Access, choose either GIH or HidHide. Follow the restart prompt and check the physical, relay and virtual controller indicators. Disable hiding to return to direct input.
- **No vibration.** In Global mode, enable Game Vibration, raise both motor levels and use Test Vibration. The test sends a request to the virtual controller. A successful physical write still needs confirmation by feel. Browsers and third-party tools may expose buttons without providing vibration.
- **Layout did not change.** Confirm the selected game, active action set and Steam connection. Check the active layout in Steam before applying again.

## Back up and restore

In Configuration Backup, choose **Back up all configurations** and open the backup folder to verify it. To restore, select the game and compare the current layout with its backups or snapshots. Before uninstalling, stop output, disable hiding and confirm Windows can see the physical controller.

[GPL-3.0-only](LICENSE) · [Third-party notices](docs/BUILD.md#notices)
