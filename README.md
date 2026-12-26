# SISR Studio

[简体中文](README.zh-CN.md) · **[User manual](docs/USER-GUIDE.md)** · [Download for Windows x64](https://github.com/giantstriker/SISR-Studio/releases/latest)

SISR Studio is a Windows application for editing Steam Input layouts and using them with games and applications outside Steam.

## What the upstream project does

[**Alia5/SISR**](https://github.com/Alia5/SISR) stands for **Steam Input System Redirector**. Steam Input applies your layout. SISR forwards the resulting controller input to the operating system through a virtual controller provided by [VIIPER](https://github.com/Alia5/VIIPER). The upstream project supports local and network forwarding.

## What this repository adds

**SISR Studio** is an unofficial fork focused on local use. It integrates the relay with a graphical layout editor, so you can configure a controller and see what it sends from the same window.

- **Edit layouts** on a controller diagram, including action sets, macros, sticks, touchpads and gyro response curves.
- **Choose where input goes.** Edit a running Steam game’s layout directly, or use a virtual Xbox, PlayStation or Switch controller in Global mode.
- **Check the result.** Compare physical input with virtual output, manage controller visibility, test vibration and restore earlier layouts.

[Read the manual](docs/USER-GUIDE.md) · [Build from source](docs/USER-GUIDE.md#development) · [GPL-3.0-only](LICENSE)
