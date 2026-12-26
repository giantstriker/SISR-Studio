# SISR Studio offline setup

Run the Windows x64 setup as the intended desktop user. Close Studio first. It installs into %LOCALAPPDATA%\Programs\SISR Studio GIH and adds a Start menu shortcut, desktop shortcut and uninstall entry for that user. Steam must be installed and signed in separately. Use Component Management to configure the Steam shortcut and layout synchronization. A moved installation may require updating an existing shortcut.

Setup checks the two USB/IP services and requests elevation if the driver is missing. Restart Windows after initial driver installation. Exit status 2 indicates an unconfirmed driver installation.

The GIH filter driver is developed separately under [GIH](../../GIH/) and is excluded from both the installer and portable archive. Installing the app alone leaves physical controller access unrestricted. Removing Studio preserves user data and shared drivers.

## Building

Run tools/qa/verify-release.py and tools/qa/verify-portable.py on the staged release, then use PowerShell 7 with NSIS supporting ExecShellWait.

    ./tools/installer/build.ps1 -Compiler 'path/to/makensis.exe'

Use -QA to test installation, upgrade, file hashes and sample user data preservation without executing drivers, creating shortcuts or registering an uninstaller. Production setup requires separate testing on clean Windows 10 and 11 systems, including elevation, restart and live output.

The builder checks the pinned hash and Authenticode signature of the included [USB/IP installer](https://github.com/vadimgrn/usbip-win2).
