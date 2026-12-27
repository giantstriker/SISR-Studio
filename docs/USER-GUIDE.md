# Getting started with SISR Studio

[Project home](../README.md) · [简体中文](USER-GUIDE.zh-CN.md) · [Download the latest release](https://github.com/giantstriker/SISR-Studio/releases/latest)

SISR Studio lets a controller button act like a keyboard key, a mouse button, or another controller button. A **layout** is a set of these assignments. Start by deciding where you want them to work.

| What do you want to do? | Which mode should you use? |
| --- | --- |
| Try a button on the desktop or play a non-Steam game | **Global**. Keep Studio running while you use the new controls. |
| Change the controls for one Steam game | **Steam game**. Apply the layout to that game while keeping other games’ layouts separate. |

If you're unsure, start with Global. All you need for the exercise below is one controller and Windows Notepad.

<a id="start"></a>
## 1. Install Studio and connect a controller

1. On the [release page](https://github.com/giantstriker/SISR-Studio/releases/latest), expand **Assets** and download **SISR-Studio-Setup-win-x64.exe** for 64-bit Windows.
2. Run the installer. Leave the option to add Studio to your Steam library as a non-Steam game checked. Sign in to Steam and launch **SISR Studio** from your library.
3. Connect one controller by USB or pair it in Windows Bluetooth settings. Open **Bindings**. Press a face button and move a stick. If the matching controls on the diagram respond, Studio is receiving your input.
4. Open **Components**. Global mode requires USB/IP. Follow the prompts if it's missing. To apply layouts to Steam, enable Steam layout sync. This enables local debugging in Steam. Save your game progress, restart Steam when prompted, then reopen Studio from your library.

Switch languages in **Settings → Language**. If you already have custom layouts, choose **Backups → Back up all** before editing.

<details>
<summary>Using the portable ZIP or can't find Studio in Steam?</summary>

Extract the entire ZIP first if you downloaded the portable version. Search your Steam library for SISR Studio. If it's missing, choose **Add a Game → Add a Non-Steam Game → Browse** and select `SISR Studio.exe` in the installed or extracted folder. Open the shortcut’s properties, enter `--engine --studio-relay` in **Launch Options**, enable Steam Input under **Controller**, then launch Studio from the library.

</details>

<a id="mode"></a>
## 2. Choose a layout

- **Global**. Select **Global** at the top right. Start with **Xbox 360** as the output and wait for **Active**. You can use this option even with a PlayStation or Switch controller. It determines which controller the game sees.
- **Steam game**. Launch your game from Steam. Switch back to Studio and select the running game at the top right. Check its name at the top left. Global output stops when you select a game.

Open the layout menu at the top left. To keep your original layout, note its name and choose **Create default gamepad layout… → Standard gamepad**. Name the new layout “Practice” and select **Create and apply**. You can switch back after the exercise.

<a id="map"></a>
## 3. Make your first assignment

**Try typing a space with your controller in Global mode.**

1. Open **Bindings → Quick**. On the diagram, select a button such as A or ×.
2. Choose **Regular → Keyboard → Space**. Check that **Output** shows Space.
3. Press **Ctrl+S** to apply. Open Notepad, type “leftright” and place the cursor between “left” and “right”.
4. Press the controller button once. If the text now reads “left right”, your assignment works.

In Steam game mode, test inside the selected game. For example, if Space makes your character jump, try the button somewhere your character can jump.

<a id="sync"></a>
**Want to undo the change?** Return to Studio, press **Ctrl+Z**, then **Ctrl+S** to apply. You can also switch back to your original layout. **Clear command** removes the assignment, so use Undo or switch layouts to restore the previous button.

With **Live sync** on, Studio tries to apply edits automatically. With it off, **Save** keeps changes locally. Press **Ctrl+S** to send them to Steam. Edit a layout in one window at a time to avoid conflicting changes.

<a id="motion"></a>
## 4. Try another control

| Goal | Steps |
| --- | --- |
| Swap one button for another | Select the original button, then choose a replacement on the **Gamepad** tab. In Global mode, check the virtual output at the bottom. |
| Give a tap and a hold different actions | Assign one command under **Regular** and another under **Long press**. |
| Move with a stick using keyboard keys | Select the stick, set its behavior to **D-pad**, then assign W, S, A and D to up, down, left and right respectively. |
| Press several keys together | Choose **Macro / Multi-bind → Add chord**, select the keys, then choose **Done → Save macro** and press Ctrl+S. |
| Control the mouse | Select a button and open **Mouse**. Choose a click or scroll direction, move to a position, or move by a distance. |

<a id="help"></a>
## 5. Troubleshooting

- **The diagram doesn't respond.** Connect just one controller. Reconnect the USB cable or check Bluetooth, then choose **Controller access → Rescan**.
- **The diagram responds but the game doesn't.** Check the selected game and layout. Enable Steam Input for the relevant library entry. Press Ctrl+S and return to the game. If the game only supports Xbox controllers, select Xbox 360 in Global mode before restarting the game.
- **Steam didn't pick up the change.** Check that you enabled Steam layout sync in **Components** and restarted Steam. Close Steam’s layout editor, check the active layout in Studio and apply again.

<a id="access"></a>
**Does one press move the menu twice?** The game may be reading both the physical and virtual controllers. If you see this, try the options under **Controller access**.

| Option | When to use it |
| --- | --- |
| Restore HID | Start here. Games can read the physical controller directly. |
| Use HidHide | Hide the physical device and let Studio pass the input along. Try this first for duplicate input in Global mode. |
| Use GIH | Studio takes control of a supported wired controller over USB. Keep it plugged in while the driver changes. |

If the controller stops working after you hide it, select **Restore HID** and wait for recovery to finish before reconnecting. Steam game mode usually needs no hiding.

<a id="rumble"></a>
**No vibration?** Open **Rumble**, enable **Game rumble**, check that motor strength is above zero and select **Test rumble**. If the test works but the game stays quiet, check the game’s vibration settings and supported controller types.

<a id="backup"></a>
**Upgrading or uninstalling?** Choose **Backups → Back up all**. Open the backup folder and copy the backup outside the installation folder. If you hid the controller, restore access and wait for recovery before quitting Studio.

<a id="development"></a>
<details>
<summary>Appendix for developers — building, packaging and licenses</summary>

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
5. After a full packaging build, run `python tools/qa/test-offline.py verification/check-30 --rounds 30 --debug --relay-race` with a new output directory. Use Windows with the project toolchain, .NET 8 SDK, Node.js and Python with Pillow. Add `--reference <reviewed screenshot directory>` to check the portable package and compare every screen in each round. Check completed rounds in `results.json`. The suite leaves installed drivers and Steam settings unchanged.
6. On 64-bit Windows, run `python tools/qa/test-engine-abi.py --rounds 30` with 64-bit Python to exercise the packaged DLL offline. This checks buffer boundaries and concurrent stop requests and records the test process handle count after each round. It does not create a virtual controller.
7. Run `python tools/qa/verify-localization.py dist verification/languages` with a new output directory. This extracts the ZIP to a temporary folder and checks Simplified Chinese, English, custom packs, malformed JSON and layout preservation. For a separate release folder, replace `dist` with `../Release`.

### Relay latency replay

After step 1, run this command from the source directory in PowerShell 7. Use a new result file for each run. The test leaves physical controllers, virtual driver attachments and Steam settings untouched.

~~~powershell
pwsh -File ./tools/qa/test-relay-latency.ps1 -Result verification/relay.json
~~~

The default replay sends continuous synthetic input at 125, 250, 500 and 1000 Hz. Timing starts at the relay pipe write and ends when a simulated host reads the USB/IP response. Add `-WaitForAck` to wait for each report or `-PacedHost` to model polling at the advertised input interval. Add `-PendingReads 4` to exercise four concurrent host reads and check order and cancellation. Run this pipe test separately from `-PacedHost` and `-WithMotion`. Use `-WithMotion` to include the Rust decoder and compare normalized input without motion, with one IMU sample and with three IMU subframes. This mode requires Python and the Rust test build. To repeat it without rebuilding, use `-WithMotion -CargoLog <log>` with a successful `pwsh -File ./build-rust.ps1 -Tests` log from the current tree. Check `actual_hz` and `input_spacing` for pauses in the sender. The pipe write and host wait can overlap, so their timings should not be added together.

P99 covers received samples only. Also check the counts for reports over 2 ms, missing samples and missed taps. Hardware sampling, the driver, Steam and the game need separate measurements on a real system.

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
| crc32fast | 1.5.6 | MIT OR Apache-2.0 |
| serde | 1.0.230 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |

### Windows runtimes and drivers

- **SDL3** © 1997–2026 Sam Lantinga, [zlib license](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/LICENSE.txt). The Windows package uses identical copies named `SDL3.dll` and `StudioPads.dll` for independent engine and editor sessions. SDL includes [HIDAPI notices](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/src/hidapi/LICENSE.txt).
- **Steam and Steam Input** are supplied by Valve. The package includes Microsoft Visual C++ x64 redistributables vcruntime140.dll and vcruntime140_1.dll (14.52.37025) for SDL, subject to Microsoft's redistribution terms. These components have separate vendor terms.
- **[usbip-win2](https://github.com/vadimgrn/usbip-win2) 0.9.8.1** provides the USB/IP driver for virtual output. The offline setup includes the [upstream license](../tools/installer/USBip.txt).
- **HidHide** is an optional controller filter. See the [component notices](../Licenses/).

### Local resources

The public source tree includes the project icon. Steam controller images are loaded from the local client. Controller PNGs, UI reference captures, runtime binaries and installer packages stay outside Git. Check each vendor's terms before redistributing a binary package.

</details>
