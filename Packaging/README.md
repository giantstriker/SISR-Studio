# R4 packaging on Windows x64

The standalone bundle uses Source/ beside Packaging/. In a Git checkout the project is at the repository root. Package.ps1 supports both layouts.

Use PowerShell 7, Git, the local Rust GNU toolchain and w64devkit. Prepare the dependencies described in [the build guide](../docs/BUILD.md) and the matching engine and drivers. This repository does not include the offline build cache.

Unpack a **clean** matching R4 portable ZIP into dist/SISR-Studio-Portable/ under the project root. Never use a running installation as the packaging template. The script packages the whole directory, including any local files left there.

- Build.cmd runs the Rust tests and publish step, refreshes the existing distribution file list and packages it. Build the Go engine separately after engine changes.
- Repack.cmd uses the existing portable files and rebuilds the installer and uninstaller only.
- The final archives and SHA-256 checksums are written to Release/. Existing outputs with those names are replaced.
