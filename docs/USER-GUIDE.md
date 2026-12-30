# SISR Studio user guide

[简体中文](USER-GUIDE.zh-CN.md) · [Project home](../README.md) · [Download 0.3.1 Beta](https://github.com/giantstriker/SISR-Studio/releases/tag/v0.3.1-beta)

Start with one controller and Windows Notepad. Your first goal is to **press a controller button and insert a space between two words**. You can check the result without launching a game.

[Install](#start) · [First binding](#map) · [Choose a game](#mode) · [Save and undo](#sync) · [Mode shift](#shift) · [Macros](#macro) · [Motion](#motion) · [In-game panel](#panel) · [Troubleshooting](#help) · [Backups](#backup)

> **Pointer stuck in a corner?** Press the shortcut shown beside **Mapping on** at the top of Studio. Check that the switch reads **Mapping off**. Press the shortcut again to resume. Studio tries **Ctrl + Alt + F10** first. If another app already uses it, check the shortcut shown in Studio. Click the shortcut to change it. Try pausing and resuming before setting up a mouse region.

<a id="start"></a>
## 1. Install Studio and connect a controller

1. **Install Studio.** Under Assets on the [release page](https://github.com/giantstriker/SISR-Studio/releases/tag/v0.3.1-beta), download `SISR-Studio-Setup-win-x64.exe` for 64-bit Windows. Choose a folder and start installation. For portable use, extract the entire `SISR-Studio-Portable-win-x64.zip` to a folder you plan to keep.
2. **Add Studio to Steam.** Copy the program path from the final installer screen. In Steam, choose **Add a Game → Add a Non-Steam Game → Browse**. Paste the path into the file name box, open it, select Studio and add it. For the portable version, browse to the extracted `SISR Studio.exe`. Skip this step if the same program is already in your library.
3. **Launch from your library.** Right-click SISR Studio in Steam and enable Steam Input under **Properties → Controller**. Leave launch options blank. Start Studio from your library.
4. **Check the connection.** Connect a controller with a USB data cable or pair it in Windows over Bluetooth. Open **Bindings** and press a face button or move a stick. The controller diagram should respond.
5. **Check Components.** Global output needs USB/IP. Enable **Steam layout sync** to apply changes from Studio. This enables local debugging in Steam. If prompted to restart Steam, save your game first, restart Steam and reopen Studio from your library.

Just exploring? Choose **Setup help → Browse or practice → Create a practice copy**. Your edits stay local and leave the original untouched. Switch back to a live layout for the next exercise.

<a id="map"></a>
## 2. Make a button type a space

1. Select **Global** at the top right and open **Bindings**. Choose **Xbox** as the target. Look for **Mapping on** and **Active** at the top.
2. Choose a SISR Studio layout at the top left. A layout is a collection of bindings saved in a `.vdf` file. If you need one, choose **Create a gamepad layout → Standard gamepad**, enter a name and select **Create and apply**. You can [back up](#backup) an existing layout first.
3. Click **A** or **×** on the diagram. In the right panel choose **Regular → Keyboard → Space**. Check that the output shows Space.
4. Select **Apply to Steam** or press **Ctrl + S**. Open Notepad, type “redblue” and place the cursor between “red” and “blue”.
5. Press the controller button once. If you see “red blue”, it worked. To restore the previous binding, return to Studio, press **Ctrl + Z**, then **Ctrl + S**.

**Why select Xbox if I have a PlayStation controller?** The diagram shows the controller in your hands. The target determines what the game sees. You can still use a PlayStation touchpad to send a keyboard key, a mouse click or an Xbox button.

<a id="mode"></a>
## 3. Choose where to use a layout

| What you want | What to select | Where to check |
| --- | --- | --- |
| Desktop controls, a non-Steam game or a game that only accepts Xbox controllers | Global. Keep Studio running | Check input and output below the diagram, then try the target app |
| Change one Steam game | Launch the game from Steam and select it in Steam game mode | Test in that game. Try jumping if Space is the jump key |
| Keep virtual output in a Steam game | Keep Global output on and open the [in-game panel](#panel) | Check the game and file names before editing |

**Layouts and action sets.** One layout can contain several action sets. For example, the right trigger can fire in an On Foot set and accelerate in a Driving set. Compare them in **Overview**. The action set menu selects the set you are editing. To switch while playing, bind **Switch set** to a button or use **Cursor switch** to choose a set for when the pointer appears and another for when it disappears.

<a id="sync"></a>
### Save, apply and undo

| Control | What happens |
| --- | --- |
| Save file only | Updates the file without asking Steam to switch layouts |
| Apply to Steam / Ctrl + S | From a live layout on the main screen, saves the file and asks Steam to apply it. Click the status beside the file name to check |
| Live sync | Automatically saves and submits edits to live layouts. Stays on across games and restarts |
| Ctrl + Z / Ctrl + Y | Undo or redo. If Live sync is off, apply again with Ctrl + S |
| Remove this binding | Clears the command for this press type. Use undo or a backup to recover an earlier binding |

After saving, check for Steam confirmation and try the control in the game. If Studio reports conflicting versions, keep copies of both and compare their names and modification times before choosing one. Avoid editing the same layout in two editors at once.

## 4. Common bindings

- **Tap and hold for different actions.** Select the same button and assign separate commands for regular and long presses. You can also assign a double press, the start of a press or its release.
- **Move with the left stick.** Select the stick, choose **D-pad**, then assign W, S, A and D to up, down, left and right. Click the center marked L3 to set the stick click separately.
- **Touch a PlayStation pad to send Xbox A.** Choose Xbox as the target. Select **Full** on the touchpad and choose **Single button**. Assign **Gamepad → A** to **Touch**. For a physical click, assign A to **Press** and clear **Touch**. Select the left or right zone to use only half the pad.
- **Group shortcuts in a menu.** Open **Virtual menu**, create a menu, assign it to a supported stick or touchpad and set a command for each item.

<a id="shift"></a>
### Temporarily change the right stick

Keep the right stick for aiming. While touching the right half of the touchpad, push the stick up to type **3**.

1. Click the right stick on the main diagram and enable **Mode shift** on the right. Choose **Modifier → Right pad touch**, then **When held → D-pad**.
2. Find the smaller diagram connected to the right stick. Click **up on the smaller diagram**, choose **Regular → Keyboard → 3** and apply to Steam. The main diagram keeps your usual aiming controls.
3. Push the stick up on its own. The main stick should light up. Touch the right pad and push again. Only the corresponding direction on the smaller stick should light up. Release the pad to return to the main stick. Finally, check that Notepad or the game actually receives 3.

A missing modifier means the alternate controls have no button assigned to activate them. If an older layout lights up but sends nothing, select the modifier again and apply. **Highlights show physical input.** Soft and full trigger pulls share a preview threshold. Center touchpad modifiers still need testing on more devices.

<a id="macro"></a>
### Press together or in sequence

Open **Macro / Multi-bind**. For **Ctrl + C**, select **Add chord**, choose Ctrl and C, then select **Done**. To press **1** and then **2**, add 1, a delay and 2 to the same track. Tracks start together and each has its own timing.

Drag blocks to reorder them or move them between tracks. Drag from an empty area to select several blocks, then use **Ctrl + C / Ctrl + V** to copy and paste. Select **Save macro to layout**, then apply from the mapping screen. The extended sequence option under **Settings** affects all layouts. Steam may shorten or ignore delays over one second.

<a id="motion"></a>
### Motion and mouse controls

Select the gyro and try **Gyro to mouse**. Choose an activation button and **Hold to enable**. Apply, then hold that button and turn the controller. **Mouse region** confines the pointer to part of the screen. Check your pause shortcut first.

If the pointer drifts while the controller is still, place it on a flat surface and select **Calibrate · 3 s**. Leave it untouched until calibration finishes. Turn off the MS curve when checking raw motion. In **Motion monitor**, choose a source and start sampling. Preview calibration affects only the preview. Virtual Xbox 360 controllers have no motion sensors. To check virtual motion, choose a supported PS or NS output.

<a id="panel"></a>
## 5. Edit without leaving your game

Enable **Settings → In-game panel**. Press **Ctrl + Alt + M** to open or close it. Click the shortcut to change it. Check the game and file names at the top left, then press **Ctrl + S** after editing. **Back to game** closes the panel. Apply first if Live sync is off.

**Steam games.** Steam game mode follows the active Steam game. In Global mode, opening the panel over a recognized Steam game also lets you edit that game's original layout. Both modes share the same file. Returning to the desktop restores your previous global layout.

**Custom games.** Start in Global mode.

1. Under **In-game panel**, choose **Steam and custom games → Manage games → Add custom game**. Select the executable that displays the game window. A separate launcher can have a different executable.
2. Select **Link layouts** and choose a Studio layout. Use **Link a separate copy** to keep edits independent. Editing a shared file affects every game using it.
3. Leave global output on. Switch to the game and choose a linked layout in the panel. Closing the panel keeps it active in the game. Studio remembers the selection next time. Returning to the desktop restores the previous global layout.

You can also manage links by expanding the game name in the desktop layout menu. Unlinking keeps the original file.

<a id="help"></a>
## 6. Troubleshooting

| Symptom | First thing to try |
| --- | --- |
| HidHide is unavailable or recovery is unconfirmed | Save your layout, exit Studio and run the new installer in the same folder. Restart Windows only if prompted, then choose **Controller access → Restore HID**. Keep your saved devices |
| The diagram does not respond | Connect just one controller, try a USB data cable and select **Controller access → Rescan** |
| The diagram responds but the game does not | Check the mapping switch, game name, layout and Steam confirmation. For Xbox-only games, select Xbox output and restart the game |
| Steam never confirms a change | Check sync in **Components** and restart Steam if prompted. Close Steam's layout editor, launch Studio from your library and apply again |
| The touchpad clicks but does not detect touch | Use a USB data cable and look for a dot that follows your finger on the diagram |
| The panel will not open | Check the panel switch, allowed games and shortcut. Bring the game to the foreground and try borderless windowed mode |

<a id="access"></a>
### A single press moves twice

The game may see both the physical and virtual controllers. Start with direct access. If input doubles, open **Controller access**.

- **HidHide** hides the physical controller. Studio sends input to Steam through a relay controller.
- **GIH** uses WinUSB to read and relay a supported wired controller. The device briefly disconnects during the switch.
- **Restore HID** removes the hiding rules Studio applied. Wait for the device to reconnect, then select **Rescan**.

<a id="rumble"></a>
### Buttons work but there is no rumble

Open **Rumble** and check game rumble and both motor levels. In Global mode, select **Test virtual feedback** and feel for vibration. If feedback arrives but the controller stays still, note the physical model, target model, connection and access mode. Use **Last error** at the bottom to copy the latest error message.

<a id="backup"></a>
### Back up, restore or uninstall

Save your layout, then choose **Backups → Back up current** or **Back up all**. To restore one, open **History**, preview the layout and choose **Restore selected**. Check which file will be replaced. Before upgrading or uninstalling, copy the backup outside the installation folder. If hiding is on, restore direct access, wait for the controller to reconnect and exit Studio normally.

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
- **HidHide** is required for both controller hiding modes. See the [component notices](../Licenses/).

### Local resources

The public source tree includes the project icon. Steam controller images are loaded from the local client. Controller PNGs, UI reference captures, runtime binaries and installer packages stay outside Git. Check each vendor's terms before redistributing a binary package.

</details>
