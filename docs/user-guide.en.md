# SISR Studio user guide

[Home](../README.md) · **English** · [简体中文](user-guide.md) · [Build from source](BUILD.md) · [Offline setup](../tools/installer/README.md)

SISR Studio is an unofficial enhanced fork of [Alia5/SISR](https://github.com/Alia5/SISR) for Windows 10 and 11 x64. To try the editor, choose **··· → Open local layout file** (打开本地布局文件) and open the [demo profile](../examples/demo.vdf). Save a copy to keep your edits.

**On this page**

[Offline installation](#offline-installation) · [First use](#first-use) · [Requirements](#requirements) · [Input verification](#input-verification) · [Controller access](#controller-access) · [Layouts and backups](#layouts-and-backups) · [Sticks, touchpads and gyro](#sticks-touchpads-and-gyro) · [Input and output indicators](#input-and-output-indicators) · [Vibration](#vibration)

## What SISR and Studio do

- **Steam Input** applies controller mappings. **SISR** receives the mapped gamepad state and passes it to **VIIPER**, which emulates a USB controller. Windows connects to that controller through USB/IP.
- **Studio** integrates SISR and VIIPER into a desktop app. It adds a visual mapping editor, action sets, macro timelines, layout sync, backups and controller access controls. **Game mode** leaves input to Steam. **Global mode** forwards input to one virtual gamepad at a time.
- This guide covers local use. Standalone operation, forwarding between computers and command-line options are described in the [upstream SISR guide](../upstream/SISR/README.md). You can leave the standalone SISR and VIIPER programs closed.

## Offline installation

Choose a package under **Assets** on the [v0.1.0-alpha release page](https://github.com/giantstriker/SISR-Studio/releases/tag/v0.1.0-alpha). GitHub's **Source code** archives are for [building from source](BUILD.md).

**Back up your files before first launch or upgrade.** If you already use Studio, release controller restrictions and exit normally. Copy your important Steam Input layouts and any existing Studio `Data` directory to a safe location. At normal startup Studio checks the current account's games and Studio shortcut, fills in missing controller variants, migrates legacy `__PS4.vdf` names to `__PS.vdf` and moves verified nonstandard originals into the backup folder.

| Package | Steps | Drivers and permissions |
| --- | --- | --- |
| Installer `SISR-Studio-Setup.exe` | Run as your usual desktop user. Setup installs into `%LOCALAPPDATA%\Programs\SISR Studio` by default and adds desktop and Start menu shortcuts. | Setup checks for and installs missing USB/IP and original HidHide drivers. It skips HidHide if HidHide or Gamepad HidHide is registered. Each system driver may request elevation separately. |
| Portable `SISRStudio-Win64.zip` | Extract the whole archive to a permanent writable folder. Keep `Engine`, `Drivers`, `assets` and `Licenses` beside `SISR Studio.exe`, then run it. | Local editing needs no drivers. For Global output, install USB/IP from **Component management** (组件管理) if missing. This package includes no controller access driver. |

1. Restart Windows after first installing drivers. In **Component management**, run **Check again** (重新检测). If setup could not confirm driver installation, check the `Drivers` directory or run setup again after restarting. Installing a driver alone leaves access restrictions off.
2. For Steam integration, install and sign in to Steam separately. If Studio cannot find it, set the Steam client directory under **App settings** and save. Enable **Steam layout sync** under Component management to submit layouts directly from Studio.
3. For initial testing, connect one physical controller and choose a mode in the upper right.

Before uninstalling, release access restrictions and exit normally. The uninstaller leaves user data and shared Windows drivers in place. Save your data and backups before deleting a portable installation. See the [offline setup notes](../tools/installer/README.md).

## First use

The table follows the left sidebar from top to bottom. Chinese labels are included so you can find the controls in the app.

| Sidebar | What you can do |
| --- | --- |
| Button mapping (按键映射) | Select a layout, edit bindings and preview input. |
| Controller vibration (手柄振动) | Test vibration and adjust motor strength. |
| Controller access (手柄访问) | Limit which applications can open a physical controller. |
| Backups (配置备份) | Copy, normalize, back up and restore layouts. |
| App settings (应用设置) | Set the Steam client and backup directories. |
| Component management (组件管理) | Check dependencies, install USB/IP and enable Steam layout sync. |

1. **Choose a mode** in the upper right. For **Game mode** (游戏模式), launch your game through Steam and select the running game in Studio. For **Global mode** (全局模式), add `SISR Studio.exe` once as a non-Steam game named **SISR Studio** and enable Steam Input for it. Keep an existing shortcut's name and AppID to retain its layout folder. You can launch other applications as usual.
2. **For Global mode**, launch Studio from Steam, choose Xbox, PS or NS and select **Start output** (启动输出) if needed. Keep Steam and Studio running. If you opened Studio from the desktop, **··· → Launch this app through Steam** (通过 Steam 启动本应用) uses your existing shortcut. If the shortcut points to an older installation, save drafts, stop output and close Steam games and apps before confirming the update. Studio backs up the shortcut in `Data/ShortcutBackups` and restarts Steam.
3. **Choose a layout** in the upper left. Select an existing VDF or **Import local layout and apply** (导入本地布局并应用). If there is no layout yet, the controller view is a preview. Choose **Create default controller mapping** (创建默认手柄映射), pick **Standard keyboard and mouse FPS** (标准键鼠FPS) or **Standard gamepad** (标准手柄), enter a name and choose **Create and apply** (创建并应用). Both templates are built in. An existing file with the same name is protected.
4. **Map a button.** In **Simple layout** (简易布局), click the button on the diagram or the command beside its line. Choose a trigger, then pick an output from the keyboard, mouse or gamepad tab. Use **Add extra command** for simultaneous commands and **Add subcommand** for the macro editor. Controller input highlights the diagram and follows action-set changes without operating the editor controls.
5. **Apply your changes.** Studio starts with draft editing by default. Choose **Apply changes** (应用改动) or press **Ctrl+S** to write to the current file. **Live sync** (实时同步) applies across layouts. Studio remembers that switch and the last mode after restart. Examples and backup previews never write back automatically.
6. **Check the result.** A saved file, a layout accepted by Steam and input received by a game are separate outcomes. Check the active layout in Steam and test the binding in the intended application. If the game receives duplicate inputs, review [controller access](#controller-access).

Global mode supports Xbox 360, DualShock 4, DualSense, DualSense Edge and Switch 2 Pro. Use the arrow next to PS to override automatic detection. Game mode uses the physical controller. All three PS models share the `__PS.vdf` file. DualSense and Edge use Steam’s `controller_ps5` type.

### Alpha limitations

- Game support for virtual devices and multiple controllers varies. Follow the target game's input rules and test the result there. Direct readers of the virtual device can receive its values before Steam applies a second mapping.
- Steam client updates can affect live sync and the native layout editor. If activation remains unconfirmed, keep a local copy and check the game, controller and layout in Steam.
- Adaptive triggers require a compatible game and a physical DualSense or Edge. The virtual device has no USB audio endpoint for native HD haptics.

### Reading the sync status

**Save changes** (保存改动) writes the layout locally. A preview without a writable path is exported as a copy. **Apply changes** (应用改动) saves and submits the current linked layout to Steam. Turn off Live sync before editing if you want to keep a draft local. The action set menu is disabled until a layout is loaded.

Steam layout sync connects Studio to the Steam editor. Enabling it creates a remote debugging marker in the Steam folder and takes effect after restarting Steam. Live sync controls automatic saves. Selecting a layout in the top-left menu still requests a layout switch when automatic saves are off.

| Status | What to do |
| --- | --- |
| Pending (待保存 / 待同步) | Apply the draft manually or wait for an automatic save. |
| Waiting for output (等待输出) | Start global output and wait for Steam to detect the virtual controller. |
| Selected (已选中布局) | Steam selected the layout. Activation is still unconfirmed. |
| Applied (已应用) | Test the binding in the intended game. |
| Unconfirmed (未确认 · 重试) | Check the game, controller and layout, then click the message to retry. |
| Paused (同步已暂停) | Read the reason at the bottom. If the game closed or both copies changed, save the draft separately before reselecting the layout. |

### Action sets

Use the **Action set** (操作集) menu to create, rename, duplicate or clear a set, or copy another set into it. For a temporary switch, choose a destination in **Switch action set**. Studio pairs a start-press command in the source set with a release command on the same button in the destination set. The gear beside the menu opens global options for switching sets when a game shows or hides its cursor.

Right-click a set name to delete it. Confirm the displayed name. Studio removes switch commands and cursor rules that refer to that set and preserves the other set numbers. You cannot delete the default set or the only remaining set. Resolve dependent layers first. **Advanced layout** (进阶布局) opens Steam's native editor for action-set layers and other advanced settings. Enable **Steam layout sync** (Steam 布局同步) under Component management to use it.

### Macros

Click a key once to add a press and a release. Drag blocks to reorder them, double-click to edit and insert delays between events. Different keys can overlap. Each press must precede its matching release. The simple editor lets you add up to three parallel sequences. This limit applies only to the simple editor.

Parallel sequences start together and accumulate delays independently. The start delay is the elapsed time before a press. The end delay is the duration between that press and its release. Each delay can be edited from 0 to 1,000 ms. The preview shows the sequence timing. Steam also takes account of when you release the physical button, so the result can vary with how long you hold it.

## Requirements

- The Rust and Slint application handles the interface, layout editing, file sync and device management. It runs without .NET, WPF, Python, PowerShell, a browser shell or a separate SISR window.
- Global mode uses Steam Input and loads the native `sisrcore.dll` in the same process. The Go code for SISR and VIIPER exchanges gamepad data in process. USB/IP still uses a local loopback connection. The engine and editor use separate SDL3 modules so each can initialize and shut down independently. The package includes the required Visual C++ x64 runtime.
- Local VDF editing requires no driver. Global virtual output requires USB/IP. Restricting physical controller access requires an available access driver. You can use USB/IP without access restrictions.
- Live layout exchange requires a running Steam client with a usable local Steam Input interface. You can keep editing VDF files while that interface is unavailable.

## Input verification

Global output requires a verified physical controller paired with Steam Input, even if you have no access driver. Studio checks the Windows controller interface, connection path, device model and Steam connection. Forwarding pauses if the controller disconnects, its Steam mapping is lost or the source cannot be verified.

**Capture from keyboard** (从键盘录入) selects the key a controller button should emit. Typing on a keyboard cannot operate the virtual controller through Studio.

If the status remains **Waiting for controller** (等待手柄), launch Studio from Steam and connect a recognized USB or Bluetooth controller. If several controllers share a model, leave one connected and restart output. Devices that expose only an anonymous XInput slot may fail verification. These checks apply to Studio alone and cannot identify every input source presented as a gamepad by firmware, hardware or other software.

## Controller access

Use this feature if a game sees both the physical and virtual controller. In **Controller access**, review the verified physical device and allowed applications. Select the device, choose **Enable access restrictions** (启用访问限制) and confirm. Steam and Studio retain access to the selected physical controller. Other applications can still open the virtual controller.

Restrictions apply to new connections. Restart a game that already opened the physical device. Windows may still list the device. After you confirm, Studio remembers the device instance and driver type. A normal exit releases the restriction. The next launch restores it for the same device or waits for reconnection. Manually pausing or releasing cancels automatic activation. Studio leaves settings alone if the driver changes, rules conflict or recovery is pending.

### Gamepad HidHide v2

Studio checks for v2 first. Each controller has an independent application list. Managing it requires administrator privileges. Pausing lets other apps connect while Studio retains control of the rule. Releasing the rule, unplugging the controller or closing the last management handle ends that controller's restriction. If another client owns the controller, release it there first.

### Original HidHide compatibility mode

Studio checks for an existing original HidHide installation **only when the v2 control interface is absent**. If v2 is busy, inaccessible or incompatible, Studio reports the error and stops the operation.

The original driver shares its device and application lists across the system. Studio manages one verified controller at a time. Both lists must be empty before a new session can start or Studio can temporarily disable inverted mode. Existing rules block changes.

**Pause is unavailable.** To finish or change controllers, choose **Restore original settings** (恢复原设置). Check the device list, application list, filtering switch and inverted mode.

If a session leaves `Data/controller-compat-v1.bin`, keep the record. Open **Controller access → Check and restore…** (检查并恢复…), review the details and confirm manually. The controller can be disconnected. Studio stops recovery if another program has changed the rules.

## Layouts and backups

### Switching layouts

Selecting a VDF in the upper-left menu submits it to Steam in the background even when Live sync is off. **Selected** (已选中布局) means Steam has selected the layout. Wait for **Applied** (已应用), then test the actual input in your game. If the association fails, the local file remains available.

- **Global mode** lists, loads and snapshots layouts from the current Studio shortcut folder. Files for previous shortcut names remain in place and can be imported manually. Start the matching virtual output first. Studio only targets the current virtual controller type and refuses to substitute a physical device if the match is missing or ambiguous. Steam's layout for the virtual device is independent of the physical layout used before forwarding. An application reading the virtual device directly may receive values before Steam applies a second mapping.
- **Game mode** turns off the SISR relay and uses Steam's native input for the physical controller. Pick a running game from the upper-right mode menu or the upper-left layout menu. Studio combines Steam running flags, game process logs and Windows process state. Starting another game leaves the current selection in place. Studio detects a new target after the selected game exits, unless there is an unsaved draft.

### Protecting and moving files

Studio backs up a layout before the first write. If both your draft and the file on disk change, Studio stops writing. Choose **··· → Save a copy** (另存副本) to preserve your edits. Use **Ctrl+Z** to undo and **Ctrl+Y** to redo. Avoid editing one layout in two programs at once.

- In **Backups**, click once to select a file. Double-click to open a live layout or preview a snapshot copy. Right-click it and choose **Apply to current mapping** (应用到当前映射) to use another game's layout for the current game or Global mode.
- To copy a layout, right-click the file and select **Copy**, then right-click the destination game and select **Paste**. A copy does not overwrite an existing file. Cross-game application and imports reuse an identical same-name file or number the new copy if its contents differ.
- Right-click a layout in the layout menu, game list or snapshot and choose **Open containing folder** (打开所在目录) to locate the file.
- Snapshots appear newest first in local time. New folder names include the date and time down to milliseconds. Older numeric folders still work. Restore an entire snapshot or right-click one file to restore just that layout. Restoration changes the corresponding live files.
- The **Manual backups** and **Deleted backups** panels scroll independently. Choose **Nonstandard layouts** (非规范布局) in the upper panel to inspect originals, then **Return to manual backups** (返回手动备份). The retention limit in **App settings** applies separately to each list. For example, saving a limit of 30 keeps up to 30 manual snapshots and 30 deletion snapshots. Older snapshots move to `Archive` and `Archive/Deleted`, respectively. Originals in `NonStandard` count toward neither limit.
- Before deleting a layout from the layout menu or Backups, check every file in the confirmation dialog. Studio moves the matching Xbox, PS and NS family in that folder to `Deleted` under the backup directory. Restore it from the **Deleted** (已删除) snapshot. Deleting a snapshot copy affects only that copy. Empty snapshots disappear. Steam Cloud may download a deleted local file again.

Switching controller models alone leaves no permanent backup. When saving layouts in a batch, Studio reuses a backup in `session` only if both batches contain exactly the same files with identical names and contents.

### Normalizing controller layouts

After adding a VDF manually or in Steam, choose **Backups → Normalize** (配置备份 → 规范化) to repeat the startup check without restarting Studio. It scans the active account's game folders and the current Studio shortcut folder. Desktop layouts, existing snapshots and other accounts are left alone.

For example, `Training.vdf` becomes `Training__Xbox.vdf`, `Training__PS.vdf` and `Training__NS.vdf`. Existing families only receive missing versions. A different layout with the same name gets a number such as `Training (2)__PS.vdf`. If the existing members disagree, Studio skips the family and reports the conflict.

During normalization, Studio migrates legacy `__PS4.vdf` layouts to `__PS.vdf`. Existing snapshots keep their original filenames.

After verification, Studio moves the original file under its original name to `NonStandard` in the backup directory. Look in the **Nonstandard layouts** (非规范布局) snapshot or choose **Open backup folder** (打开备份目录).

## Sticks, touchpads and gyro

- **Sticks.** On each outer ring, click the top, bottom, left or right sector to select a direction. Click the center to edit L3 or R3. The dot follows the stick's angle and travel. Direction sectors and center clicks light up independently, even without bindings. The diagram treats the inner 8% as centered. Direction highlights and action-set tracking activate at about 42% travel and release at about 30%. These display thresholds leave controller output unchanged.
- **Analog movement.** Selecting a direction alone changes nothing. **Assigning the first direction command switches that stick to Steam's D-pad behavior in the current action set and stops analog movement.** To keep analog movement, leave those directions unbound. Undo with **Ctrl+Z** or change the stick behavior in Steam's advanced layout.
- **Behavior and touchpads.** Select a stick sector or the PlayStation touchpad, then use **Behavior** (行为) at the top of the right panel. Switch sticks or touchpad regions to configure clicks, touches, directions and scrolling. Existing whole-pad layouts retain whole-pad input. For **Create mode shift** (创建模式切换), choose the button to hold and the alternate behavior. A new virtual menu attaches to the current input. Add, bind or remove its items in Simple layout.
- **Gyro.** The right-grip icon turns blue when Studio detects a physical gyro, even if its mapping is off. In PS and NS views, a gray icon still opens the editor. In Xbox view the icon appears only when a physical sensor is available. Click the icon on the right grip to open gyro settings.

### Behavior settings and calibration

Choose Basic or Advanced settings for the selected stick or touchpad behavior. Flick Stick includes angle calibration and dead zones. Selecting an action set in the editor only changes the view. Trigger the switch on the controller before testing it.

Supported gyro modes allow multiple activation buttons. Choose whether to enable or disable the gyro while held, or toggle it on a press.

For Mouse Region, select **Show calibration guides** (显示校正线). The green dot marks the center and the pale blue overlay shows the movement range. Adjust the position and size, then select **Hide calibration guides** (关闭校正线). Zero width restricts movement to the vertical axis. Zero height restricts it to the horizontal axis.

## Input and output indicators

In Simple layout, **Physical controller · Preview** (实体手柄 · 预览) shows a preview of mapped input. The diagram independently highlights raw physical controls. **Virtual controller · Output** (虚拟手柄 · 输出) reads buttons and stick directions from Studio's virtual device. It never substitutes physical input, keyboard or mouse activity when the device is unavailable.

Read events from left to right. Held inputs stay highlighted and remain visible for about seven seconds after release. Stopping output, disconnecting, switching modes or leaving Simple layout clears the virtual history. Studio keeps this history in memory.

## Vibration

Open **Controller vibration** (手柄振动). Changes save automatically. **Test vibration** (测试振动) sends a brief pulse to the single verified physical controller. Studio suspends feedback if several physical controllers are connected or it cannot identify a unique destination.

- In Global mode, Studio forwards game feedback from the NS, PS or Xbox virtual controller by default. Forwarding stops after five seconds without a fresh feedback packet.
- In Game mode, Steam and the game control native vibration. The game must support it. Studio's intensity controls affect local cues and Global mode forwarding.
- Both modes support action-set change cues (on by default) and mapped-button cues (off by default). A button cue signals the press itself. It does not confirm a double press or long press.
- Adjust the left and right motors separately from 0% to 200%. Output stops at the hardware maximum. If local cues interfere with native vibration, switch both cues off.

In Global mode, select DualSense or Edge and enable game feedback to relay adaptive trigger commands to one verified physical DualSense or Edge. Motor sliders do not adjust trigger resistance. The vibration test only exercises the motors. The virtual device has no USB audio endpoint for native HD haptic waveforms.
