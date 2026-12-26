# SISR Studio user manual

[Project home](../README.md) · [简体中文](USER-GUIDE.zh-CN.md) · [Download](https://github.com/giantstriker/SISR-Studio/releases/latest)

[Installation](#start) · [Modes](#mode) · [Mapping](#map) · [Steam sync](#sync) · [Sticks and gyro](#motion) · [Controller access](#access) · [Vibration](#rumble) · [Backups](#backup) · [Troubleshooting](#help) · [Development](#development)

<a id="start"></a>
## 1. Install and check your first controller

You can edit a local VDF file offline. Sign in to Steam for live mappings. Start with one controller so you can identify which device is producing each signal.

1. **Choose a Windows x64 package.** Run Setup or extract the full Portable ZIP to a writable folder. Keep the helpers, engine and drivers together. Before upgrading, create a backup and copy it outside the installation folder.
2. **Check your Steam library.** Reuse the existing SISR Studio shortcut to keep its layout directory. If missing, add `SISR Studio.exe` as a non-Steam game, name it SISR Studio and enable Steam Input in the shortcut’s controller settings.
3. **Check components.** Launch Studio from Steam. Global output requires USB/IP. Open Component Management (组件管理), install missing components as prompted and complete any requested restart. Check basic input before enabling controller hiding.
4. **Verify input.** Open Button Mapping (按键映射). Press a face button and move a stick. If the diagram does not respond, check the connection and the device indicators at the lower left.

**To practice offline**, use **··· → Open local layout file** (打开本地布局文件…) to open the [sample layout](../examples/demo.vdf) from the source tree. Change a button and use **Save a copy** (另存副本) to preserve the original.

<a id="mode"></a>
## 2. Choose the target

### A Steam game

1. Launch the game from Steam. Select its name in the upper-right mode menu. This stops Global output and lets Steam handle the physical controller.
2. Choose an existing layout at the upper left or select **Create default mapping** (创建默认手柄映射…). Choose the standard gamepad or keyboard/mouse FPS template, name it and select **Create and apply**. A template preview alone is not an active layout.
3. Test in the game. Starting a second game leaves the current target selected. Save or discard a pending draft before changing games.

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

Parallel sequences start together and accumulate delays independently. The start delay is the elapsed time before a press. The end delay is the duration between that press and its release. Each delay can be edited from 0 to 1,000 ms. The preview shows the sequence timing. Steam also takes account of when you release the physical button, so the result can vary with how long you hold it.

For a Shift+A chord, arrange Shift down → A down → A up → Shift up. To stagger two presses, insert a delay between the two down events.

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

In Simple layout, **Physical controller · Preview** (实体手柄 · 预览) shows a preview of mapped input. The diagram independently highlights raw physical controls. **Virtual controller · Output** (虚拟手柄 · 输出) reads buttons and stick directions from Studio's virtual device. It never substitutes physical input, keyboard or mouse activity when the device is unavailable.

Read events from left to right. Held inputs stay highlighted and remain visible for about seven seconds after release. Stopping output, disconnecting, switching modes or leaving Simple layout clears the virtual history. Studio keeps this history in memory.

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
5. After a full packaging build, run `python tools/qa/test-offline.py verification/check-20 --rounds 20 --relay-race` with a new output directory. Use Windows with the project toolchain, .NET 8 SDK, Node.js and Python with Pillow. Add `--reference <reviewed screenshot directory>` to check the portable package and compare every screen in each round. Check completed rounds in `results.json`. The suite leaves installed drivers and Steam settings unchanged.
6. On 64-bit Windows, run `python tools/qa/test-engine-abi.py --rounds 20` with 64-bit Python to exercise the packaged DLL offline. This checks buffer boundaries and concurrent stop requests and records the test process handle count after each round. It does not create a virtual controller.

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
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |

### Windows runtimes and drivers

- **SDL3** © 1997–2026 Sam Lantinga, [zlib license](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/LICENSE.txt). The Windows package uses identical copies named `SDL3.dll` and `StudioPads.dll` for independent engine and editor sessions. SDL includes [HIDAPI notices](https://github.com/libsdl-org/SDL/blob/ea3042350d3aac4b83ae83047185ba703d8f0a5c/src/hidapi/LICENSE.txt).
- **Steam and Steam Input** are supplied by Valve. The package includes Microsoft Visual C++ x64 redistributables vcruntime140.dll and vcruntime140_1.dll (14.52.37025) for SDL, subject to Microsoft's redistribution terms. These components have separate vendor terms.
- **[usbip-win2](https://github.com/vadimgrn/usbip-win2) 0.9.8.1** provides the USB/IP driver for virtual output. The offline setup includes the [upstream license](../tools/installer/USBip.txt).
- **HidHide** is an optional controller filter. See the [component notices](../Licenses/).

### Local resources

The public source tree includes the project icon. Steam controller images are loaded from the local client. Controller PNGs, UI reference captures, runtime binaries and installer packages stay outside Git. Check each vendor's terms before redistributing a binary package.
