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
2. Choose an installation folder and select **Start installation**. Setup keeps existing drivers and installs missing ones. Use **Driver settings** only to reinstall a driver.
3. On the completion screen, select **Copy path**. In Steam, choose **Add a Game → Add a Non-Steam Game → Browse**. Paste the path in the file name box, open it and add the program. Skip this step if your library already has a shortcut to the same file.
4. In your Steam library, open **SISR Studio → Properties → Controller**, enable Steam Input, and launch Studio from the library. **Launch Options can stay empty.** You can skip **Copy arguments** in the installer. If your existing shortcut already has `--engine --studio-relay`, you can keep it.
5. Connect one controller by USB or pair it in Windows Bluetooth settings. Open **Bindings**. Press a face button and move a stick. If the matching controls on the diagram respond, Studio is receiving your input.
6. Open **Components**. Global mode requires USB/IP. Follow the prompts if it's missing. To apply layouts to Steam, enable Steam layout sync. This enables local debugging in Steam. Save your game progress, restart Steam when prompted, then reopen Studio from your library.

Choose **Settings → Theme** for **Steam** (dark blue), **Mist** (translucent panels), or **Eclipse** (graphite and amber). Theme and language changes apply immediately in both the main window and the in-game panel. Click **Save settings** after changing folders or the number of backups. If you have custom layouts, start with **Backups → Back up all**.

**Want to practice first?** Choose **Setup help → Browse or practice → Create a practice copy**. Try editing it and press **Ctrl+S** to save a copy. Your original stays intact. When ready, use the menu at the top left to select a game or Studio layout to apply to Steam.

<details>
<summary>Using the portable ZIP or can't find Studio in Steam?</summary>

Extract the entire ZIP first if you downloaded the portable version. Search your Steam library for SISR Studio. If it's missing, choose **Add a Game → Add a Non-Steam Game → Browse** and select `SISR Studio.exe` in the installed or extracted folder. Open **Properties → Controller** for the shortcut, enable Steam Input, leave **Launch Options** empty, and launch Studio from the library.

</details>

<a id="mode"></a>
## 2. Choose a layout

- **Global**. Select **Global** at the top right. Click **Xbox** and wait for **Active**. The game sees an Xbox 360 controller even if you use a PlayStation or Switch controller.
- **Steam game**. Start the game in Steam. Select it at the top right in Studio. If the in-game panel asks how to edit, choose **Stop output and use game mode**. The game and Steam handle the input directly.

**Edit the controller in your hands.** When Studio recognizes one controller, the center diagram follows it. In Global mode, the Xbox, PS and NS selector at the top sets what the game receives. Switching updates the controller type in the open layout and keeps your touchpad bindings. The Xbox 360 has no touchpad of its own, but you can map the PS4 touchpad to an Xbox button or a keyboard key.

Look below the controller for the two rear buttons on DualSense Edge, the Capture button on Switch Pro, or all three on Switch 2 Pro. Select one to assign it. The labels at the end of the lines show what the game receives.

With HidHide or GIH active, the bottom left shows your physical controller, the relay Steam reads and the virtual output sent to the game. Supported PS and Switch controllers use a matching relay model. Xbox pads use an Xbox 360 compatible relay. When changing pads, let the relay reconnect. Unrecognized generic pads keep the existing compatibility mode.

Open the layout menu at the top left. To keep your original layout, note its name and choose **Create default gamepad layout… → Standard gamepad**. Name the new layout “Practice” and select **Create and apply**. You can switch back after the exercise.

### Compare and change bindings

In **Bindings**, check the layout and action set first. Click a control on the diagram and choose a command on the right. In a macro, use the choices below the timeline. Double-click a block to edit it there. Pause the pointer over an unfamiliar feature to see what it does, which controls it affects and when it applies.

- **Compare action sets.** Open **Overview** and read across a row to compare the same button in different sets. A dash means unassigned. Browsing keeps the current set. To edit, go back to the diagram and pick a set from the toolbar.
- **Switch sets with the pointer.** In **Layout and action sets**, choose the set used when the pointer appears and when it disappears. For example, switch to menu controls when the pointer appears and return to combat when it disappears.
- **Remap a button.** Select a button on the controller and choose a press type, such as a double press or a long press. Pick the output on the right. Open **Macro / Multi-bind** for simultaneous commands or a timed sequence.
- **Return the pointer on release.** Under **Mouse → Move to (X, Y)**, enter the coordinates and turn on **Return cursor on release**. Choose **Unset** to leave this choice out of the layout.
- **Adjust a camera command.** Under **More commands**, choose **Edit settings** next to the command, adjust its values and select **Save command**. Custom settings for **Rotate view** and **Face input direction** are experimental. Try them on a copy of the layout in your game first.
- **Tune a stick, touchpad or gyro.** Select the control on the diagram and choose a behavior. Scroll down the right panel with the mouse wheel, drag the scrollbar or use Page Up and Page Down. Drag a slider or click its value to type an exact number. Choose **Unset** to let Steam decide that setting again.
- **Set a mouse region.** Click the outer ring of the right stick, then select **Mouse region** under **Behavior**. Choose **Show guides** to check the screen position. Scroll down to adjust the position and size.
- **Use a two-stage trigger.** Select **Left trigger** and open **Trigger bindings** to assign separate commands to **Soft pull** and **Full pull**. Back in the right panel, scroll down to adjust the soft pull threshold. Keep **Analog output** enabled if a game needs gradual acceleration or braking.
- **Use the right stick as a D-pad while holding a bumper.** Click the outer ring of the right stick on the controller. Turn on **Mode shift** at the top right of the mapping panel. Two buttons appear. Under **Modifier**, choose a bumper or click it on the controller diagram. Click **When held** and select **D-pad**. Click the new controls outside the controller to assign actions while the bumper is held. The original controls keep their regular bindings. Use **Modifier** to change just the button or **When held** to change just the behavior. Release the bumper to return to normal. Confirming removal deletes the alternate bindings. Press Ctrl+Z to undo.
- **Create a menu.** In **Virtual menu**, create a radial menu, touch menu or hotbar, assign commands to its items and use **Input links** to link it to a stick or trackpad. Edits affect every input sharing that menu. Unlink the menu before deleting it.
- **Use longer macro delays.** Turn on **Settings → Extra features → Extended sequences (experimental)**. Across all layouts, start delays and hold times can each reach 60 seconds per group. Live sync can try to restore shortened delays. Turning it off pauses recovery and keeps existing times. Steam may limit playback, so try it in your game first.

**Unset** means the file has no value for this setting. The **Unset** button removes just that value. Some options depend on the controller, behavior or game. Look under **Game actions** for actions supplied by the game. Studio keeps existing action set layers and unrecognized settings.

Choose **Done** to return to your layout. Your usual sync settings still apply. Check the status after using **Apply to Steam**. The Steam controller layout window can stay closed throughout.

### Use the PS4 touchpad as the Xbox A button

1. Connect a DualShock 4 (DS4). In **Global** mode, click **Xbox**. If the relay is active, the **Physical → Relay → Virtual** cards at the bottom left should show **DualShock 4 → DualShock 4 → Xbox 360**.
2. Open **Bindings → Quick**. On the diagram, click **Full** along the bottom of the touchpad. This covers the whole surface. For just one half, choose **Left** or **Right**.
3. Open the **Behavior** menu on the right (it may show **Behavior · None**) and choose **Single button**. Each area keeps its own settings. To use only the full pad, set **Behavior** to **None** for each half, then return to **Full**.
4. Under **Touchpad commands**, click the command beside **Touch** and choose **Gamepad → A**. If you prefer a physical click, assign A to **Press** and clear **Touch**.
5. Press **Ctrl+S** to apply. Lightly touch the pad and look for A in the virtual output at the bottom. To test in Notepad, change **Touch** to **Keyboard → Space**, apply again and try it there.

Touch and left/right detection require full input reports with finger positions. If clicks register over Bluetooth but no dot follows your finger on the diagram, try a USB data cable.

### Edit a layout in the game

**Follow Steam games in Global mode.** Save a global layout and start virtual output first. The desktop edits your Studio layout. When you open the panel in a recognized Steam game, Studio loads its last confirmed VDF and keeps your virtual controller and access mode. Check the game and filename in the panel toolbar. Use the file menu to choose another layout for that game. Saving updates the original game file used by Steam game mode. Switching away restores your global layout.

Studio remembers your layout for each Steam account and game. If the saved choice is unavailable, Studio looks for the most recently modified usable layout. Finish any pending edits before switching. Hover or press Tab to focus a shortened filename to see its full name.

**Custom games**. The panel opens in Steam games only by default. To use it in other games, follow these steps in Global mode.

1. Under **Settings → In-game panel**, choose **Steam and custom games**. Select **Manage games → Add custom game** and choose the program that owns the game window.
2. Choose **Link layouts** beside the game and link an existing Studio layout. Edits to a shared file affect every linked game. For a separate setup, choose **Link a separate copy**. It uses the last saved file and leaves the original and the current output unchanged.
3. Enable the panel and global output. The first time you focus the game, Studio uses the first valid linked layout. After that it remembers your last choice. In the panel, use the top-left menu to switch, link, or unlink layouts. Closing the panel keeps your selection active. Switching to the desktop restores your previous global layout. If you had no desktop layout, the first layout stays active.

You can also expand the game name in the desktop layout menu to edit layouts or manage links without starting the game. Unlinking leaves the file in place.

The default shortcut is **Ctrl + Alt + M**. In **Settings → In-game panel**, click the shortcut and press a new combination to save it. Use Ctrl or Alt with a letter or number, optionally with Shift, or press F1 through F11. Press Esc to cancel or click **Reset** to restore the default.

Keep Studio running and press the shortcut in the game. Check the game name and layout before assigning a command. Press **Ctrl+S** to apply. **Apply and return** waits for Steam to confirm. **Back to game** or the shortcut just closes the panel. Unsaved edits stay in the editor and Live sync keeps running if enabled.

- With several Steam games running, game mode follows the game you bring to the front. Switching to a browser or Studio keeps the current selection. Finish any pending edits, macro changes or sync before switching games.
- When prompted, **Edit with global output** keeps the virtual controller active. Check the filename to avoid editing a layout shared with other games.
- Use windowed or borderless fullscreen. The panel may be unavailable in exclusive fullscreen. If the shortcut is busy or Studio cannot identify the game, select it manually in Studio. To disable the shortcut, turn off **Settings → In-game panel**.

<a id="map"></a>
## 3. Make your first assignment

**Try typing a space with your controller in Global mode.**

1. Open **Bindings → Quick**. On the diagram, select a button such as A or ×.
2. Choose **Regular → Keyboard → Space**. Check that Space appears after the arrow on the right.
3. Press **Ctrl+S** to apply. Open Notepad, type “leftright” and place the cursor between “left” and “right”.
4. Press the controller button once. If the text now reads “left right”, your assignment works.

In Steam game mode, test inside the selected game. For example, if Space makes your character jump, try the button somewhere your character can jump.

<a id="sync"></a>
**Want to undo the change?** Return to Studio, press **Ctrl+Z**, then **Ctrl+S** to apply. You can also switch back to your original layout. **Remove this binding** clears only the selected press type.

**Where do edits go?** For a Studio or game layout, **Ctrl+S** means **Apply to Steam**. **Save file only** updates the local file without sending the change to Steam. Enabling **Live sync** saves edits and tries to apply them automatically for this and subsequent layouts. In the macro editor, **Ctrl+S** first adds the macro to the layout.

Click the status beside the filename for **Layout details**. Saving the file, getting confirmation from Steam and seeing the result in the game are separate checks. If you see **Review conflict**, compare the times and edits shown. When possible, Studio uses the newer version and keeps a copy of the other one. A tie pauses saving. To resolve a conflict manually, save a copy of the draft before reloading.

Use **Tab** or **Shift+Tab** to move, **Enter** to choose and **Esc** to go back one step. Missed an error? Select **Last error** at the bottom to read or copy it.

<a id="motion"></a>
## 4. Try another control

| Goal | Steps |
| --- | --- |
| Swap one button for another | Select the original button, then choose a replacement on the **Gamepad** tab. In Global mode, check the virtual output at the bottom. |
| Give a tap and a hold different actions | Assign one command under **Regular** and another under **Long press**. |
| Move with a stick using keyboard keys | Select the stick, set its behavior to **D-pad**, then assign W, S, A and D to up, down, left and right respectively. |
| Press several keys together | Choose **Macro / Multi-bind → Add chord**, select the keys and choose **Done → Save macro to layout**. If Live sync is off, press Ctrl+S to apply. |
| Control the mouse | Select a button and open **Mouse**. Choose a click or scroll direction, move to a position, or move by a distance. |

<a id="help"></a>
## 5. Troubleshooting

- **The diagram doesn't respond.** Connect just one controller. Reconnect the USB cable or check Bluetooth, then choose **Controller access → Rescan**.
- **The diagram responds but the game doesn't.** Check the selected game and layout. Enable Steam Input for the relevant library entry. Press Ctrl+S and return to the game. If the game only supports Xbox controllers, click **Xbox** in Global mode before restarting the game.
- **Steam didn't pick up the change.** Check that you enabled Steam layout sync in **Components** and restarted Steam. Close Steam’s layout editor, check the active layout in Studio and apply again.

<a id="access"></a>
**Does one press move the menu twice?** The game may be reading both the physical and virtual controllers. If you see this, try the options under **Controller access**.

| Option | When to use it |
| --- | --- |
| Restore HID | Remove Studio’s hiding rules. Rules set by other applications may still apply. |
| Use HidHide | Hide the physical device and let Studio pass the input along. Try this first for duplicate input in Global mode. |
| Use GIH | Studio takes control of a supported wired controller over USB. Keep it plugged in while the driver changes. |

If the controller stops working after you hide it, select **Restore HID**. Keep the controller connected until recovery is confirmed. Retry if needed. **Controller access → Check double input** explains the options.

<a id="rumble"></a>
**No vibration?** Open **Rumble**, enable **Game rumble** and return both motors to 100%. Choose **Test physical controller** in Steam game mode or **Test virtual feedback** in Global mode. Check that you feel it. A successful write confirms only the software step.

**Check motion**. Choose a source in **Motion monitor** and start sampling. Preview bias affects only this page. Virtual Xbox 360 has no motion sensors. Select a supported physical controller or a PlayStation or Switch output to check motion.

**Back up or restore**. Save the layout file, then choose **Backups → Back up current**. To restore, open **History** and select a backed-up layout. Its menu offers a read-only preview. **Restore selected** shows the source and destination. After you confirm, Studio backs up the original before restoring.

<a id="backup"></a>
**Upgrading or uninstalling?** Choose **Backups → Back up all**. Open the backup folder and keep a copy outside the installation directory. If you hid your controller, restore direct access and wait for recovery before exiting Studio.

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
