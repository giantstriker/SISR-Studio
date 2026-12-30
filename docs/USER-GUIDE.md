# SISR Studio user guide

[简体中文](USER-GUIDE.zh-CN.md) · [Project home](../README.md) · [Download](https://github.com/giantstriker/SISR-Studio/releases/latest)

## First launch

1. On 64-bit Windows, run `SISR-Studio-Setup-win-x64.exe` or extract the entire portable ZIP. Connect your controller via USB or Bluetooth.
2. Add `SISR Studio.exe` to Steam as a non-Steam game. Enable Steam Input for it, leave launch options blank and start Studio from your library.
3. Enable **Steam layout sync** under **Components**. This enables local debugging in Steam. If prompted, restart Steam and relaunch Studio from your library.

## Choose a mode and try a binding

- **Steam game** edits the layout for a game you launch from Steam.
- **Global** works with desktop apps, non-Steam games and games that need a virtual controller. Check that USB/IP is ready, choose an output your game supports and keep Studio running.

**Try typing a space.** In Global mode, open or create a layout and turn mapping on. Bind A or × to **Regular → Keyboard → Space**. Press **Ctrl + S** to apply it to Steam. Test the button in Notepad. To undo, return to Studio and press **Ctrl + Z**, then **Ctrl + S**.

## Common tasks

| Goal | How |
| --- | --- |
| Give one button several actions | Bind regular presses, double taps and long presses separately. For a sequence, add buttons and delays to a macro. |
| Temporarily change a stick | Enable **Mode shift**, choose an activation button and target mode, then set the alternate bindings. Release the button to switch back. |
| Switch all controls | Create action sets for walking and driving. Switch with a button or when the pointer appears or disappears. |
| Aim with motion | Choose **Gyro to mouse**, **Hold to enable** and an activation button. If the pointer drifts, lay the controller flat and calibrate for 3 seconds. |
| Edit while playing | Enable the in-game panel. The default shortcut is **Ctrl + Alt + M**. For a custom game, add its executable in Global mode and link a layout first. |
| Restore a layout | Save a copy under **Backups** and restore it from **History** when needed. |

## Troubleshooting

- **Pointer stuck?** Press your mapping shortcut to pause or resume. It defaults to **Ctrl + Alt + F10**.
- **One press registers twice?** Try HidHide under **Controller access**, or GIH for supported wired controllers. Choose **Restore HID** to make the controller visible again.
- **HidHide unavailable or recovery unconfirmed?** Back up your layouts, exit Studio, reinstall the latest version in the same folder and try **Restore HID** again.

[Build and packaging](https://github.com/giantstriker/SISR-Studio/blob/v0.3.1-beta/docs/USER-GUIDE.md#development) · [Credits and licenses](../Licenses/Studio.txt)
