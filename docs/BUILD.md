# Building on Windows x64

[简体中文](BUILD.zh-CN.md) · [Home](../README.md)

Start with Git for Windows, PowerShell and the Windows `tar.exe` command. Use this local GIH development tree with its Git metadata and SDL headers.

```powershell
Set-Location "sisr studio gih"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\verify-upstream.ps1
```

The Studio build uses only SISR's SDL headers. Run `git submodule update --init --depth 1` to check out the other pinned submodules as well.

## Toolchains

| Tool | Tested version | Location |
| --- | --- | --- |
| [Rust GNU x64](https://rustup.rs/) | 1.100.1 | `.build/tools/rust/bin/rustc.exe` or the rustup stable GNU toolchain |
| [Go](https://go.dev/dl/) | 1.27.5 | `.build/tools/go/bin/go.exe` or on PATH |
| [w64devkit](https://github.com/skeeto/w64devkit/releases) | 2.12.1 | Extract so `.build/tools/w64devkit/bin/gcc.exe` exists |
| Python and Pillow | 3.12, 13.0 | Optional package and image checks |

For rustup, run `rustup toolchain install stable-x86_64-pc-windows-gnu`. Keep all PowerShell calls below in separate processes. The scripts set compiler and cache paths for each build. The Rust build temporarily maps an unused drive letter so GNU tools can work with spaces in folder names.

## Build the editor

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build-rust.ps1 -Online -Tests
```

This downloads the locked Rust dependencies, runs tests and builds `target/release/sisr-studio.exe`. The editor can build before the controller engine is available.

Studio includes its GIH client in `src/hid/gih.rs`. The app builds without the WDK. To compile the filter separately and run its policy tests, use `./GIH/Verify.ps1 -Tools <tools-directory>`. The resulting .sys is unsigned. The script does not install the driver.

## Build a complete local package

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\fetch-runtime.ps1 -Drivers
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\relay\build-engine.ps1 -Online
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build-rust.ps1 -Online -Tests -Publish
```

The first command verifies downloads against pinned SHA-256 values. It extracts SDL3 from SISR's Windows release and creates two copies so the engine and editor can manage SDL separately. The `-Drivers` option downloads only the USB/IP installer for packaging. It does not run it. For SDL, the build stages the x64 Microsoft VC 14.52.37025 redistributable DLLs from the local installer cache. If the cache is unavailable, supply `-CrtDirectory` pointing to the corresponding x64 redistributable directory containing `vcruntime140.dll` and `vcruntime140_1.dll`. Both files are hash checked and packaged under Engine. End users do not need the build cache.

The second command tests and builds `sisrcore.dll`. The executable checks a pinned engine hash. Different toolchains or intentional engine edits can change it. Review the staged DLL, exported functions, dependency versions and test results before updating `CORE` in [engine.rs](../src/engine.rs). Never approve an unknown binary just to pass the check.

The third command publishes the editor as `releases/rust/SISR Studio.exe`. To start it from PowerShell at the repository root, run `& ".\releases\rust\SISR Studio.exe"`. The controller view reads artwork from the local Steam installation. Local PNG fallbacks, private reference screenshots, personal data and runtime binaries are excluded from Git.

Install a compatible signed GIH driver separately for physical input restrictions. The Studio installer and portable package both omit the filter driver.

With the dependency caches populated, omit `-Online` and use `build.cmd` for incremental Rust tests and publishing. Rebuild the engine separately when changing the overlay.

## Check the package

```powershell
python tools/qa/verify-release.py
python tools/qa/verify-portable.py
```

The first command checks native imports and file hashes and creates `releases/packages/SISRStudio-Win64.zip`. The second verifies the USB/IP installer is the only driver payload, extracts that ZIP to a temporary directory, runs the probe and UI tests with only Windows system folders on PATH, and records results under `verification/rust/`. Visual comparisons also run against 46 active references from the optional 54-image set. The eight former editor pages now open in Steam.

Release checks verify the GIH broker entry point. The portable probe expects a line beginning with GIH. Seeing the backend name does not prove that a rule is active.

The automated checks use synthetic controller input. Live Steam output, driver behavior, game compatibility and physical controller timing require a separate device test.

## Optional rumble test

With USB/IP installed, stop Studio output and disconnect other virtual controllers and Xbox devices before running this isolated test. The build uses the cached Go dependencies.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\relay\build-engine.ps1 -StageOnly -BuildRumbleProbe
python relay/test-rumble.py --probe
```

The probe temporarily attaches one virtual controller at a time. It checks strong and weak motor commands, stop events and device removal for Switch 2 Pro, DualShock 4, DualSense, DualSense Edge and Xbox 360. The two DualSense models also receive left and right trigger commands. It tests the Windows-to-VIIPER path. Physical motor response requires a separate test with a connected controller.
