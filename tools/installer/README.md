# SISR Studio offline setup

Run the Windows x64 setup as the intended desktop user. Close Studio first. It installs into %LOCALAPPDATA%\Programs\SISR Studio and adds a Start menu shortcut, desktop shortcut and uninstall entry for that user. Steam must be installed and signed in separately. Use Component Management to configure the Steam shortcut and layout synchronization. A moved installation may require updating an existing shortcut.

USB/IP and original HidHide are machine-wide drivers. Approve their individual Windows elevation prompts when required. Setup checks the two usbip2 services and skips original HidHide when HidHide or GamepadHidHide is already registered. It does not enable access restrictions or delete controller rules. Restart Windows after first installing drivers. If detection fails, check the Drivers directory and the original vendor installers. Exit status 2 indicates unconfirmed driver installation.

Original HidHide compatibility mode shares the system rule lists. Existing rules block Studio access management. When enabled with empty lists, the temporary rule can prevent other apps opening the chosen physical controller. Release the restriction or exit Studio normally before switching software or uninstalling. Removing Studio preserves user data and shared drivers. An interrupted session can require recovery from the same installation.

## Building

Run tools/qa/verify-release.py and tools/qa/verify-portable.py on the staged release, then use PowerShell 7 with NSIS supporting ExecShellWait.

    ./tools/installer/build.ps1 -HidHide 'path/to/HidHide_1.5.230_x64.exe' -Compiler 'path/to/makensis.exe'

Use -QA to build a separate isolated installer that skips driver execution, shortcuts and uninstall registration. This verifies installation, upgrade, file hashes and preservation of sample user data on uninstall. The production artifact still needs a clean Windows 10 and Windows 11 VM test including UAC, reboot, actual device output and coexistence with existing HidHide rules.

[HidHide 1.5.230](https://github.com/nefarius/HidHide/releases/tag/v1.5.230.0) and [USBip](https://github.com/vadimgrn/usbip-win2) are embedded unchanged. The builder checks both Authenticode signatures and pinned hashes.
