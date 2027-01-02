# SISR Studio user guide

[简体中文](USER-GUIDE.zh-CN.md) · [Project home](../README.md) · [Download for Windows x64](https://github.com/giantstriker/SISR-Studio/releases/latest)

[Setup](#setup) · [Modes](#modes) · [Saving and sync](#sync) · [Bindings](#bindings) · [Controller access](#access) · [Motion](#motion) · [Diagnostics](#testing) · [Backups and updates](#backup) · [Troubleshooting](#help)

<a id="setup"></a>
## 1. Installation and startup

| Task | Requirements |
| --- | --- |
| View or edit a local layout | 64-bit Windows. You can edit a VDF file without a connected controller. |
| Apply a layout to Steam | Install Steam, sign in and enable **Steam layout sync** in Studio. |
| Create a virtual controller in Global mode | Launch Studio from your Steam library with Steam Input enabled. Check that the USB/IP driver is ready. |

1. Run the **Setup** installer or extract the entire **Portable** archive to a permanent folder. Both editions require the driver for virtual controller output.
2. Connect your controller. Check whether your Steam library already has a Studio shortcut pointing to the current installation. If necessary, add `SISR Studio.exe` as a non-Steam game. Enable Steam Input for the shortcut and leave launch options blank.
3. Launch Studio from the Steam library and open **Components**. Install any missing components required for your setup. If the driver status requests a reboot, restart Windows and rescan.
4. Enable **Steam layout sync**. This enables local debugging in Steam. If prompted, exit Steam completely, restart it and reopen Studio from the library.

Start with direct controller access. In **Controller test**, check that moving a stick or pulling a trigger changes the readings before configuring virtual output.

<a id="modes"></a>
## 2. Choosing a mode and target device

### Steam game mode

Use this mode to edit the native Steam Input layout for a particular game. Select **Steam game**, open **Bindings**, choose the game and layout, and check the game name and active action set. Apply the layout and launch the game through Steam. Steam handles input directly, so global virtual output can remain off.

### Global mode

Use this mode for desktop applications, games from other launchers or software that expects a particular controller model.

1. Select the physical controller to map in the bottom bar. If several are connected, check the model and confirm the switch. Games may still read the other controllers directly.
2. Under **Bindings → Target for game**, select the model the game accepts. Choose Xbox 360 for XInput-only games. For native motion controls, choose a PlayStation or Switch model supported by the game.
3. Select a layout and enable mapping. Wait for the expected virtual model to appear in the lower-left status panel before launching the game. Keep Steam and Studio running.

**Per-game layouts**\n\nOpen **Manage games → Add custom game**, select the game's executable and choose **Link layouts**. If a launcher starts a separate game process, select the game process. Enable the **In-game panel** and use **Ctrl + Alt + M** to show or hide it by default.

<a id="sync"></a>
## 3. Saving, applying and verifying changes

A VDF file stores a Steam Input layout. Saving the file, selecting it in Steam and receiving input in the game are separate steps. **Layout details** shows file, sync and output status.

| Action or status | Meaning |
| --- | --- |
| Save file only | Writes changes locally without requesting a layout switch in Steam. Turn off **Live sync** first if you want local changes only. |
| Apply to Steam | Saves the layout and asks Steam to apply it. Close Steam's own controller layout editor first to prevent conflicting writes. |
| Live sync | Automatically saves and attempts to apply changes to eligible layouts. For a batch of edits, turn it off and apply once when finished. |
| Save a copy | Used for templates, examples, backup previews and local files. Steam does not automatically select the copy. |
| Waiting for Steam / No Steam confirmation | Studio has no confirmation yet. Check the sync component, target game and controller before retrying. |
| Steam selected layout / Steam refreshed layout | Steam confirmed selection or refresh. Verify that the target application receives the intended input. |

**Ctrl + S** runs the save action shown in the current editor. In the macro editor it saves the macro to the layout. Check sync status after returning to the layout. Use **Ctrl + Z** to undo and **Ctrl + Y** to redo.

### Verify a binding end to end

In Global mode, open a layout eligible for **Apply to Steam** and check the active action set. Select A or × and assign **Regular → Keyboard → Space**. Apply the change, place the cursor between two characters in Notepad and press the button once. A single space should appear. Undo the edit and reapply the layout. This verifies keyboard mapping. Check virtual gamepad output separately.

<a id="bindings"></a>
## 4. Editing a layout

| Goal | Procedure |
| --- | --- |
| Assign multiple actions to one button | Select the button on the diagram. Configure regular presses, long presses, double taps or chords separately. Check which press type is selected before clearing a binding. |
| Run a sequence | Arrange inputs and delays in the macro editor. Check that button presses have matching releases, then save the macro to the layout. |
| Tune sticks and triggers | Start with a small dead zone and increase it until the stick rests without unintended input. Anti-deadzone can compensate for a game's initial response threshold. Set soft and full trigger pulls separately. |
| Divide a trackpad into directions | Select the left or right pad, choose **D-pad** or **Button pad**, then bind each direction. For touch activation, turn off **Requires click** for that pad's current behavior. |
| Select actions from a menu | Create a virtual menu, assign commands to its entries and bind the menu to the desired control. |

### Mode shifts and action sets

A **mode shift** changes one control temporarily. For example, hold the left bumper to use the right stick as a mouse, then release it to restore stick input.

1. Choose **Shift control** on the controller diagram and select the right stick.
2. Set **Modifier** and **When held** in the sidebar, then enable **Mode shift**.
3. Select the secondary icon below the main diagram to edit the alternate settings or directional bindings. Normal and shifted gyro settings can also be configured independently. Edit L3 and R3 clicks on the main diagram.
4. Apply the layout and test with the modifier released and held.

Use **action sets** to change several bindings together. For example, create separate sets for walking and driving. Include a way to switch back in each set. Use **Cursor switch** to select sets based on pointer visibility.

<a id="access"></a>
## 5. Controller access and duplicate input

If a game reads both physical and virtual devices, a single press may move a menu twice or join a second player. Select the intended controller in the game first. If the conflict persists, open **Controller access**.

| Access method | When to use it |
| --- | --- |
| Native HID | Physical controller → Windows driver → Steam Input<br>Games can also read the physical device. Seeing both controllers may cause double input. |
| HidHide | Physical controller → Native driver → HidHide filter → Steam Input<br>Steam and Studio retain direct access. The filter hides the physical controller from games. |
| GIH | Wired controller → WinUSB → GIH relay controller → Steam Input<br>GIH.Switch replaces the native driver, blocking native game input. Supported wired devices only. |

Global gamepad output: Steam Input → SISR → VIIPER (USB/IP) → Virtual controller → Game. Steam Input sends keyboard and mouse commands directly.

To stop hiding the device, choose **Restore HID** and wait for confirmation before disconnecting. Pausing mapping alone does not restore device access.

The **original Steam Controller** supports direct access. To prevent duplicate desktop input, Studio backs up the desktop layout and selects a blank one for that controller. The selection persists after exit. Switch back manually in Steam to restore desktop controls. The second generation currently has only an [offline VDF inspection interface for developers](TRITON.md).

<a id="motion"></a>
## 6. Gyro aiming and sensor forwarding

- **Control the mouse with motion**. In **Bindings**, select the gyro, choose **Gyro to mouse → Hold to enable** and set LT as the activation key. Apply the layout. Rotate while holding LT, then release LT and continue rotating. Pointer movement should stop on release. This works with Xbox 360 output if the game accepts mouse input.
- **Send motion data to the game**. Choose a supported virtual PS or Switch model, enable **Forward motion sensors** and restart output. Check the physical controller and virtual output separately in **Motion monitor**. Virtual Xbox 360 has no motion channel.
- **MS mouse output curve (experimental)** works with direct input, HidHide and GIH. Apply Gyro to Mouse in Steam, then enable the curve in App Settings. The default profile passes movement through. A mouse stick temporarily bypasses the curve, which fades back in after recentering. Other simulated mouse input may be misidentified.

If the game processes both mouse and native motion input, test each method separately to avoid counting the same rotation twice.

<a id="testing"></a>
## 7. Input, output and rumble diagnostics

**Controller test** displays trigger travel from 0 to 255 and as a percentage, plus stick positions and raw axes. Stick Y is negative upward and positive downward. Check rest, full travel and return to center. Test the motors separately. A setting of 100% preserves the original strength and 0% disables that motor.

Report rates count reports received or submitted over the last second. The physical channel counts input reports, the relay counts writes to the relay and the virtual channel counts output submissions. These rates can differ and do not measure USB polling frequency. A dash indicates that no count is available.

In **Motion monitor**, select a source and choose **Start sampling**. Hold the controller still, rotate it horizontally, tilt it vertically, then hold it still again. Compare the stages in order.

| Source | What to check |
| --- | --- |
| Controller | Angular velocity should change during rotation. If it stays flat, check sensor support, sensor activation and whether the current connection provides motion reports. |
| Relay | Check only when using a relay. If physical readings change but relay readings do not, check controller hiding and the relay connection. |
| Virtual output | Verify that the model supports motion and output was restarted after enabling forwarding. If the graph changes but the game does not respond, check the selected device and the game's motion settings. |

For persistent angular velocity at rest, choose **Output bias · 3 s** on supported outputs and hold the controller still throughout calibration. **Preview bias** affects the monitor display only.

<a id="backup"></a>
## 8. Backups, recovery and updates

1. **Back up**. Save your changes before choosing **Backups → Back up current** or **Back up all**. Snapshots use the version saved on disk.
2. **Restore**. Back up the current version first. Open **History**, check the layout and timestamp, then choose **Restore selected**. Reopen the restored layout, review it and apply it to Steam.
3. **Update or uninstall**. Verify your backups. Restore direct access if hiding is enabled, save layouts and exit Studio. Extract portable updates in full to keep the application and engine versions together. Check the Steam shortcut if the installation path changes.

<a id="help"></a>
## 9. Troubleshooting

| Symptom | Checks in order |
| --- | --- |
| Mapping interferes with mouse or keyboard control | Press **Ctrl + Alt + F10** to pause mapping, correct the binding and resume. If customized, use the shortcut shown in the top bar. |
| No edits take effect | Close Steam's layout editor. Check the game, layout, action set and modifier. Confirm that **Apply to Steam** is available and review the sync acknowledgement. |
| File saved but still waiting for output | Check that Studio was launched through Steam, USB/IP is ready, mapping is active and the virtual model in the lower-left panel matches the target. |
| usbip-win2 driver not found | Rescan USB/IP under **Components**. Restart Windows first if a reboot is pending. If the issue persists, review the installation log and repair the affected component. |
| Controller missing after disabling hiding | Rescan in **Controller access**, confirm **Restore HID** completed, then reconnect the controller and check Steam's device list. |
| In-game panel missing | Check the panel setting and shortcut. For custom games, verify the executable path, linked layout and that the game window is in the foreground. |

[Project home](../README.md) · [Report an issue](https://github.com/giantstriker/SISR-Studio/issues) · [Licenses and credits](../Licenses/Studio.txt)
