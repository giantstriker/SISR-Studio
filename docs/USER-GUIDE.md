# SISR Studio user manual

[Project home](../README.md) · [简体中文](USER-GUIDE.zh-CN.md) · [Download](https://github.com/giantstriker/SISR-Studio/releases/latest)

[Installation](#start) · [Modes](#mode) · [Mapping](#map) · [Steam sync](#sync) · [Sticks and gyro](#motion) · [Controller access](#access) · [Vibration](#rumble) · [Backups](#backup) · [Troubleshooting](#help) · [Development](#development)

<a id="start"></a>
## 1. Install and check your first controller

You can edit a local VDF file offline. Sign in to Steam for live mappings. Start with one controller so you can identify which device is producing each signal.

1. **Choose a Windows x64 package.** Run Setup or extract the full Portable ZIP to a writable folder. Keep the helpers, engine and drivers together. Before upgrading, create a backup and copy it outside the installation folder.
2. **Check the Steam entry.** Setup selects **Add to Steam library (non-Steam game)** by default. The desktop shortcut is a separate option. Check the result after installation and enable Steam Input in the entry’s controller properties. Upgrades retain the recognized entry’s name, ID and layout folder.
3. **Check components.** Launch Studio from Steam. Global output requires USB/IP. Open Component Management (组件管理), install missing components as prompted and complete any requested restart. Check basic input before enabling controller hiding.
4. **Verify input.** Open Button Mapping (按键映射). Press a face button and move a stick. If the diagram does not respond, check the connection and the device indicators at the lower left.

If Studio cannot write to the installation’s `Data` folder, it stores editor preferences, macro records and default backups in a folder specific to the installation path under `%LOCALAPPDATA%\SISR Studio\Editor`. Writable portable copies keep these files alongside Studio. The previous default backup location follows this change. Studio preserves custom locations and leaves existing backups in place.

**To practice offline**, use **··· → Open local layout file** (打开本地布局文件…) to open the [sample layout](../examples/demo.vdf) from the source tree. Change a button and use **Save a copy** (另存副本) to preserve the original.

### Choose a display language

On first launch Studio follows the Windows display language. It uses Simplified Chinese for Chinese locales and English for other locales without a matching pack. Open **Settings → Language** to select **System default**, **简体中文** or **English**. Changes take effect immediately and persist across launches. Layout names, VDF data, Steam commands and backend logs keep their original text.

Select **Language folder** to open the active directory and get the full `en-US.example.json` template. The default installation uses `%LOCALAPPDATA%\SISR Studio\Languages`. A writable portable copy uses `Languages` next to the executable. Save a UTF-8 file such as `fr-FR.json` in that folder and reopen the language menu.

```json
{
  "schema": 1,
  "id": "fr-FR",
  "name": "Français",
  "fallback": "en-US",
  "strings": {
    "应用设置": "Paramètres",
    "已识别 {0} 个布局文件": "{0} configurations détectées"
  }
}
```

Keep the Chinese source keys and all numbered placeholders. You can reorder the placeholders in a translation. Set `fallback` to `en-US` or `zh-CN` for missing translations. Use a unique language ID. Studio reads only the top level of the folder and skips `*.example.json`, invalid packs and files larger than 2 MiB.

### If Setup reports that Studio is running

Studio can still be sending output or restoring devices with its window hidden. Save your layout, check the process IDs in Setup and allow a normal exit. Respond to any save prompts in Studio. **Cancel wait** stops installation. It cannot recall a close request already sent. If Setup identifies a copy in another folder, close that copy first.

Setup waits up to 30 seconds. If an older installer destroyed the internal message window of a single registered Studio process owned by the current user, Setup may ask separately whether to end that process. The default is **No**. Choosing **Yes** can discard unsaved layouts. Steam settings may need to be restored on the next launch. Setup skips this option if it detects a save dialog.

Setup then waits for the controller helpers to exit and checks device recovery before replacing files. Resolve any active session or recovery warning and retry.

### If the Steam entry is missing

- Setup uses the Windows desktop user. With Steam running, it tries the client’s existing local interface only after checking the account and library. It never forces Steam to quit or enables debugging. If prompted, save your game, exit Steam from its menu, then choose **Retry**. Canceling skips registration and leaves Studio installed.
- With Steam closed, Setup needs an unambiguous account. Conflicting accounts, unreadable shortcuts, unrelated programs with the same name, custom working directories and custom launch options block automatic changes. Setup backs up an existing library before changes under `%LOCALAPPDATA%\SISR Studio\ShortcutBackups`.
- If Setup reports an interrupted registration, exit Steam and keep both `shortcuts.vdf` and `.sisr-shortcuts.original` if present under the account’s `userdata\<account ID>\config` folder. Retry Setup with Steam closed. Setup restores a missing library only when the recovery file matches its backup byte for byte. If both files exist, back them up and check them before replacing a file or creating another shortcut.
- For a portable copy or skipped registration, check for an existing entry first. If none exists, choose **Add a Game → Add a Non-Steam Game → Browse**, select `SISR Studio.exe` from your install or extraction folder, name it SISR Studio and set the launch options to `--engine --studio-relay`. Enable Steam Input for this shortcut and start it from the library.

<a id="mode"></a>
## 2. Choose the target

### A Steam game

1. Launch the game from Steam. Select its name in the upper-right mode menu. This stops Global output and lets Steam handle the physical controller.
2. Choose an existing layout at the upper left or select **Create default mapping** (创建默认手柄映射…). Choose the standard gamepad or keyboard/mouse FPS template, name it and select **Create and apply**. Once Studio confirms the account and target game, it creates a standard gamepad layout called `controller.vdf` for the detected controller if the game has no usable layout or only a recognized empty autosave. Studio preserves existing mappings and uses a numbered filename if the name is taken.
3. Test in the game. Starting a second game leaves the current target selected. Save or discard a pending draft before changing games.

Steam can name an autosave after the device, for example `controller_ps5.vdf`. In the Steam folder, check `steamapps\common\Steam Controller Configs\<account>\config\<AppID>\`. [Valve also documents](https://partner.steamgames.com/doc/features/steam_controller/iga_file?l=english) the `userdata\<account>\241100\remote\controller_config\<AppID>\<save name>.vdf` path for layouts explicitly saved as local configurations. While Steam is starting, Studio may show a template preview. Check the selected game and layout file and confirm that Steam has applied it.

### An external game or desktop application

1. Launch Studio from the Steam library. If already open from the desktop, use **··· → Launch through Steam** (通过 Steam 启动本应用…). Save other work before accepting a Steam restart.
2. Select **Global mode** (全局模式) at the upper right. Start with Xbox 360. Wait for **Output active** (正在输出), then choose a matching layout at the upper left. Start with a standard gamepad layout.
3. Press a button and check the virtual output row. Open the target application and verify a menu movement or a confirmation press. Leave Steam and Studio running.

| Family | Output | When to use it |
| --- | --- | --- |
| Xbox | Xbox 360 | First test or XInput-only games |
| PS | DualShock 4, DualSense, DualSense Edge | Choose a model the game supports from the arrow beside PS |
| NS | Switch Pro, Switch 2 Pro | Choose the supported generation beside NS |

Switching models reconnects the virtual device. Wait for it to appear and check the selected layout. Some games detect controllers only at startup. Select the model before reopening those games. Global layouts belong to the Studio shortcut, while game layouts belong to the selected game.

<a id="map"></a>
## 3. Build and test a mapping

**Map a face button to Space.** Load an editable layout. In Simple Layout (简易布局), click a face button, choose a regular press and select Space under Keyboard. Click Apply Changes. Focus a text field, place the cursor between two words and press the button once. Check for one space. To test gamepad output instead, bind a different face button under Gamepad and watch the virtual output row.

Open **Macro / Multi-binding** (宏 / 多重绑定), click **Add simultaneous press** (添加同时按下), select the keys and click **Done** (完成多键). Use a macro when the order or timing matters.

The keyboard, numpad, mouse and gamepad each have their own tab. Page Up, Page Down and the arrow keys sit to the right of the main keyboard. Numpad digits have their own bindings. Gamepad symbols follow the output controller type.

On the **Mouse** tab, choose **Move to (X, Y)** for a target such as `960, 540` or **Move by (ΔX, ΔY)** for a relative offset such as `-20, 10`. Enter two integers separated by a comma. Reopening the command restores the saved values.

**System and camera commands**. Select a button and a press type, then choose **System / Camera** (系统 / 视角) to the right of **Macro / Multi-binding**. Screenshot, recording, touchscreen, volume and all three camera commands appear on one page. Clicking a command binds it to the selected input. Press Esc to cancel or Ctrl+Z to undo an edit. Some commands require compatible Steam features or hardware.

### Action sets

Use the **Action set** (操作集) menu to create, rename, duplicate or clear a set, or copy another set into it. For a temporary switch, choose a destination in **Switch action set**. Studio pairs a start-press command in the source set with a release command on the same button in the destination set. The gear beside the menu opens global options for switching sets when a game shows or hides its cursor.

Right-click a set name to delete it. Confirm the displayed name. Studio removes switch commands and cursor rules that refer to that set and preserves the other set numbers. You cannot delete the default set or the only remaining set. Resolve dependent layers first. **Advanced layout** (进阶布局) opens Steam's native editor for action-set layers and other advanced settings. Enable **Steam layout sync** (Steam 布局同步) under Component management to use it.

**Hold to aim.** Duplicate the default set, name it Aim and reduce aiming sensitivity there. In the default set, add a switch to Aim on the left trigger while keeping its normal aiming command. Apply the layout, hold the trigger, then release it. Confirm that the original set returns. Selecting a set in the editor changes the view only.

### Macros

Click a key once to add a press and a release. Drag blocks to reorder them, double-click to edit and insert delays between events. Different keys can overlap. Each press must precede its matching release. The simple editor lets you add up to three parallel sequences. This limit applies only to the simple editor.

The first toolbar row groups simultaneous presses, key group editing, delay and preview. Click the number beside the clock to set the delay in milliseconds, then click **Delay** (延迟) to insert it. Use the second row to create a sequence or delete the selected empty sequence. One sequence always remains. The third row lets you copy, paste or delete selected blocks.

Use the horizontal scrollbar to inspect long sequences. Drag from empty space to select blocks, then delete, move them between rows or copy with Ctrl+C. Select a block and press Ctrl+V to paste after it, or select a sequence header to append.

Each row has separate settings. 未设 means the field is absent from the VDF. 混合 means commands have different values. If Invert Input shows 旧值, select On or Off and save to replace the legacy field.

Parallel sequences start together and accumulate delays independently. The start delay is the elapsed time before a press. The end delay is the duration between that press and its release. In normal mode each of these two values can range from 0 to 1,000 ms. The preview shows the sequence timing. Steam also takes account of when you release the physical button, so the result can vary with how long you hold it.

For a Shift+A chord, arrange Shift down → A down → A up → Shift up. To stagger two presses, insert a delay between the two down events.

### Extended sequence (unstable)

1. Back up your layout. Open the macro editor for the button and press type you want to change. Enable **Extended sequence** (延长序列（不稳定）) at the upper right. The setting applies only to this macro.
2. Enter 3000 beside the clock and insert a delay, or double-click a delay block to edit it. For each action, the total time to press and the time held can each reach 60,000 ms. Preview, save the macro and save the layout. Canceling the draft discards the new setting.
3. For automatic recovery, keep Studio running with Live sync enabled and the Steam layout and editor state accessible. If a protected delay drops to 1,000 ms, Studio checks the source, target, commands and file revision. It backs up the file before restoring matching delay fields. Studio attempts at most two automatic restorations per saved configuration while the layout is open, at least five seconds apart. Review the restored local file and choose **Apply changes** to submit it to Steam if needed.
4. If the source is unclear, the Steam editor is busy or you have a draft, check the macro. **Restore original delays** (恢复原延迟) edits the draft only. Save it after review. Save the current values instead to accept Steam’s change. To stop protection, turn the switch off and save. This leaves existing long values intact.
5. The record is local and tied to the path of the saved Steam layout. Check it again after a rename, export or computer change. **Verify timing in the game.** Steam may shorten, ignore or rewrite delays even when the preview and VDF show the intended values.

<a id="sync"></a>
## 4. Save and apply layouts

**Save changes** (保存改动) writes the layout locally. A preview without a writable path is exported as a copy. **Apply changes** (应用改动) saves and submits the current linked layout to Steam. Turn off Live sync before editing if you want to keep a draft local. The action set menu is disabled until a layout is loaded.

Steam layout sync connects Studio to the Steam editor. Enabling it creates a remote debugging marker in the Steam folder and takes effect after restarting Steam. Live sync controls automatic saves. Selecting a layout in the top-left menu still requests a layout switch when automatic saves are off.

Use **Apply changes** or `Ctrl+S` to submit your edit. Enable **Steam layout sync** under Component Management if you need the native Steam editor. You can still edit local files when the connection is unavailable.

When editing in the advanced Steam layout editor, finish the edit and close that page first. A controller change, a different layout selection or a conflicting file edit can interrupt a sync. Save your draft separately and check the active device and layout before retrying.

| Status | What to do |
| --- | --- |
| Pending (待保存 / 待同步) | Apply the draft manually or wait for an automatic save. |
| Waiting for output (等待输出) | Start global output and wait for Steam to detect the virtual controller. |
| Selected (已选中布局) | Steam selected the layout. Activation is still unconfirmed. |
| Refreshed (已刷新布局) | Steam refreshed the layout. Test the actual bindings in the intended game. |
| Unconfirmed (未确认 · 重试) | Check the game, controller and layout, then click the message to retry. |
| Paused (同步已暂停) | Read the reason at the bottom. If the game closed or both copies changed, save the draft separately before reselecting the layout. |

<a id="motion"></a>
## 5. Sticks, touchpads and gyro

- **Sticks.** On each outer ring, click the top, bottom, left or right sector to select a direction. Click the center to edit L3 or R3. The dot follows the stick's angle and travel. Direction sectors and center clicks light up independently, even without bindings. The diagram treats the inner 8% as centered. Direction highlights and action-set tracking activate at about 42% travel and release at about 30%. These display thresholds leave controller output unchanged.
- **Analog movement.** Selecting a direction alone changes nothing. **Assigning the first direction command switches that stick to Steam's D-pad behavior in the current action set and stops analog movement.** To keep analog movement, leave those directions unbound. Undo with **Ctrl+Z** or change the stick behavior in Steam's advanced layout.
- **Behavior and touchpads.** Select a stick sector or the PlayStation touchpad, then use **Behavior** (行为) at the top of the right panel. Switch sticks or touchpad regions to configure clicks, touches, directions and scrolling. Existing whole-pad layouts retain whole-pad input. For **Create mode shift** (创建模式切换), choose the button to hold and the alternate behavior. A new virtual menu attaches to the current input. Add, bind or remove its items in Simple layout.
- **Gyro.** The right-grip icon turns blue when Studio detects a physical gyro, even if its mapping is off. In PS and NS views, a gray icon still opens the editor. In Xbox view the icon appears only when a physical sensor is available. Click the icon on the right grip to open gyro settings.

### Behavior settings and calibration

Choose Basic or Advanced settings for the selected stick or touchpad behavior. Flick Stick includes angle calibration and dead zones. Selecting an action set in the editor only changes the view. Trigger the switch on the controller before testing it.

Supported gyro modes allow multiple activation buttons. Choose whether to enable or disable the gyro while held, or toggle it on a press.

For Mouse Region, select **Show calibration guides** (显示校正线). The green dot marks the center and the pale blue overlay shows the movement range. Adjust the position and size, then select **Hide calibration guides** (关闭校正线). Zero width restricts movement to the vertical axis. Zero height restricts it to the horizontal axis.

**Tune a motion curve.** Select an activation button and test small adjustments with a slow turn, then check a fast turn. When using MS preprocessing, calibrate the linear base first. Adjust the response curve next and add smoothing or dead zone only as needed. For separate hip-fire and aiming curves, select the Aim action set and enable its independent curve. Change one parameter at a time in the same scene.

<a id="access"></a>
## 6. Controller access and input checks

The physical controller is in your hands. The relay presents input to Steam. The virtual output is the controller the target application sees. A virtual device may appear before you connect the physical pad.

1. If one press triggers two actions, close other remappers and check whether the application sees both the physical and virtual pads.
2. Open **Controller Access** (手柄访问). Choose one mode. GIH takes over supported USB devices through WinUSB. HidHide keeps the native HID path and controls device visibility. Reopen Studio if prompted.
3. Compare the two signal rows and test one press in the game. To restore direct access, choose **Disable hiding** (取消屏蔽), wait for completion and reconnect the pad.

The two rows at the bottom of Simple layout highlight held inputs. Released inputs dim for about seven seconds. In a narrow window the row reserves space for each active category, then gives priority to held inputs. If the row runs out of space, hover over **+N** to see the held and recently released inputs for that row. Leaving the layout or minimizing the window clears the display. Studio does not log individual keyboard or mouse events.

- **Physical controller** (实体手柄) shows native buttons, sticks and available touch contacts, including while virtual output is stopped.
- **Controller · Keyboard · Mouse** (手柄 · 键盘 · 鼠标) shows controller output in gold, keyboard in teal and mouse in violet. Global mode covers Xbox 360, DualShock 4, DualSense, DualSense Edge, Switch Pro and Switch 2 Pro. GIH and HidHide use the same display. The intermediate controller is excluded.
- **Sent** (引擎已发) means the local virtual device stream accepted a complete report. **Local** (本地已发) means the standalone mapper submitted it. **Read back** (已回读) indicates a matching device reading. **Waiting for pairing** (待配对) means the USB controller is online but has no active Steam gamepad mapping. A keyboard-only layout may never produce a gamepad button event.
- **Synthetic** (系统合成) indicates Windows-generated keyboard or mouse events. Other remappers can generate these too. **Virtual USB** (虚拟 USB) indicates an identified VIIPER keyboard or mouse. Ordinary physical typing and mouse input are excluded. Steam keyboard and mouse mappings work independently of USB takeover. The embedded engine creates controllers only, so the unsupported USB keyboard and mouse takeover and blocking controls are unavailable.

In Steam game mode, Steam sends input directly to the game. Studio displays only identifiable Steam controller slots and observed keyboard or mouse events. Exclusive access may prevent a controller reading. In either mode, check the final response in the target application.

### Unlock Steam polling rate (experimental)

In **Settings**, turn on **Unlock Steam polling rate** below the Steam folder. The switch starts off and saves changes automatically. It targets active polling across the Steam client. Studio leaves game VDFs, startup shortcuts and idle polling untouched.

- **Connect.** Studio uses the existing Steam layout sync connection. If prompted, review the option under **Components**, enable it if desired and restart Steam yourself. The polling switch never enables remote debugging. If Steam is closed, Studio waits for it to start.
- **Verify.** Studio saves the current interval before requesting `controller_rate 0`. Confirmation requires a separate query that returns 0. If the console API or the original value is unavailable, Studio skips the write. If a write cannot be confirmed, it keeps the recovery record. Select **Retry**, or enter just `controller_rate` in the Steam console to inspect the current value.
- **Restore.** Turning the switch off in the same Steam session restores the previous value and checks it again. Studio preserves an existing zero or a later manual change. Choose **Reapply** to override that change. Closing Studio leaves Steam running. If the switch stays on, Studio checks again on launch and when it detects a new Steam session.
- **Latency.** Steam reports the setting in microseconds. A readout of 0 confirms the requested value. Measure actual polling separately. With fresh reports and uniformly timed arrivals, increasing actual sampling from 500 Hz to 1000 Hz reduces average waiting at this stage from about 1 ms to 0.5 ms. Controller reports, system scheduling and frame rate still affect total latency. Turn this off if CPU usage or stutter increases.

<a id="rumble"></a>
## 7. Test vibration from the virtual controller

1. In Global mode, start output and open **Controller Vibration** (手柄振动). Enable Game Vibration and reset both motors to 100%. Turn off action-set and button cues during the test.
2. Click **Test Vibration**, then try each motor separately. The request goes to the virtual controller, returns through the engine and is written to the physical device.
3. **No matching feedback** points to the virtual model or output state. **Feedback received but write failed** calls for checking the physical connection and access mode. After a successful write, confirm the vibration by feel.
4. Trigger a known vibration event in the target game. If only a website fails, check whether the browser offers a vibration actuator for that model. Reading buttons and sending rumble are separate capabilities.

In Game mode, Steam and the game handle rumble. At 0% the selected motor is off. At 100% the original strength is preserved. Higher settings remain subject to hardware limits.

<a id="backup"></a>
## 8. Back up, copy and restore

Set the backup folder and retention limit in App Settings. In **Backups** (配置备份), choose **Back up all configurations** (立即备份全部配置) and open the backup folder to verify the timestamp. Manual and deleted backups have separate retention counts.

- In **Backups**, click once to select a file. Double-click a layout in the current target to adapt and apply it. Double-clicking a snapshot or another game’s file opens a preview. Right-click it and choose **Apply to current mapping** (应用到当前映射) to use another game's layout for the current game or Global mode.
- To copy a layout, right-click the file and select **Copy**, then right-click the destination game and select **Paste**. A copy does not overwrite an existing file. Cross-game application and imports reuse an identical same-name file or number the new copy if its contents differ.
- Right-click a layout in the layout menu, game list or snapshot and choose **Open containing folder** (打开所在目录) to locate the file.
- Snapshots appear newest first in local time. New folder names include the date and time down to milliseconds. Older numeric folders still work. Restore an entire snapshot or right-click one file to restore just that layout. Restoration changes the corresponding live files.

Before restoring, make a fresh snapshot. To recover one layout, right-click that file in the desired snapshot. Restore a whole snapshot only when you want to roll back all corresponding files. Return to the target game or Global mode, select the restored layout and verify it in use. To recover a deleted layout, check Deleted Backups. Steam Cloud can download a locally deleted file again.

<a id="help"></a>
## 9. Troubleshooting and removal

| Symptom | First check |
| --- | --- |
| Physical preview works but virtual output is empty | Launch through Steam, select Global mode and wait for output. Try a standard gamepad layout. |
| Keyboard commands work but gamepad buttons do not | Bind a Gamepad command, check the output row and reopen the game with Xbox 360 selected. |
| An old layout is missing | Check the Steam account, game, shortcut and controller family. Import the file from the previous shortcut folder if needed. |
| A test application detects the controller but cannot vibrate it | Compare the built-in test status, physical sensation and the external result as described in section 7. |

If the virtual device fails to detach, Studio pauses automatic restarts. You can still disable hiding. Wait for the old virtual controller to disappear in Windows, then enable output manually. Studio will check again before restarting.

Before removing Studio, back up your layouts, stop output and disable hiding. Confirm Windows can see the physical controller and exit Studio. Use the uninstaller for an installed copy. Keep the optional drivers if other applications need them. The uninstaller preserves personal data and backups and stops if it cannot confirm controller recovery. For a portable copy, save personal files first. Removing the folder leaves installed system drivers in place.


---

<a id="development"></a>
## Appendix · Development and packaging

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
