# Building on Windows x64

Start with Git for Windows, PowerShell and the Windows `tar.exe` command. Use a Git clone so the build can verify both upstream trees and access the pinned SDL submodule.

```powershell
git clone https://github.com/giantstriker/Steam-Input-Studio-Rust.git
Set-Location Steam-Input-Studio-Rust
git submodule update --init --depth 1 upstream/SISR/deps/SDL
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

This downloads the locked Rust dependencies, runs tests and builds `target/release/steam-input-studio.exe`. The editor can build before the controller engine is available.

## Build a complete local package

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\fetch-runtime.ps1 -Drivers
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\relay\build-engine.ps1 -Online
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build-rust.ps1 -Online -Tests -Publish
```

The first command verifies downloads against pinned SHA-256 values. It extracts SDL3 from SISR's Windows release and creates two copies so the engine and editor can manage SDL separately. The `-Drivers` option downloads the two installers for packaging. It does not run them. The native SDL runtime also uses the Microsoft Visual C++ x64 runtime.

The second command tests and builds `sisrcore.dll`. The executable checks a pinned engine hash. Different toolchains or intentional engine edits can change it. Review the staged DLL, exported functions, dependency versions and test results before updating `CORE` in [engine.rs](../src/engine.rs). Never approve an unknown binary just to pass the check.

The third command publishes to `releases/rust/`. The controller view reads artwork from the local Steam installation. Local PNG fallbacks, private reference screenshots, personal data and runtime binaries are excluded from Git.

With the dependency caches populated, omit `-Online` and use `build.cmd` for incremental Rust tests and publishing. Rebuild the engine separately when changing the overlay.

## Check the package

```powershell
python tools/qa/verify-release.py
python tools/qa/verify-portable.py
```

The first command checks native imports and file hashes and creates `releases/packages/SteamInputStudio-Rust-Win64.zip`. The second extracts that ZIP to a temporary directory, runs the probe and UI tests with only Windows system folders on PATH, and records results under `verification/rust/`. Visual comparisons also run when the optional 54 baseline images are present.

The automated checks use synthetic controller input. Live Steam output, driver behavior, game compatibility and physical controller timing require a separate device test.
