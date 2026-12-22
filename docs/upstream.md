# Upstream source and Studio changes

Steam Input Studio Rust continues the full history of [Alia5/SISR](https://github.com/Alia5/SISR). The first fork commit relocates the SISR tree unchanged and imports the matching VIIPER release. The Studio editor and build overlays are separate commits.

| Directory | Source revision | Pinned Git tree |
| --- | --- | --- |
| `upstream/SISR` | [SISR main at 1bf4c6f](https://github.com/Alia5/SISR/tree/1bf4c6f068722cd431c7a4d9fd99fa65172945f9) | `09075398aa38b1bfd98fcbd6750db6f1bc4c1f14` |
| `upstream/VIIPER` | [VIIPER v0.9.0](https://github.com/Alia5/VIIPER/tree/ef817d51ca1175c86c6c485c0bf52822c5d6ae49) | `678e3845e4c199005e7f0dc7c41f375c54c05ace` |

The SISR snapshot contains the code of release v0.6.2 with two subsequent documentation commits. The [root submodule configuration](../.gitmodules) resolves all three original gitlinks. The editor is based on Rust and Slint. [SISR](../upstream/SISR/README.md) and [VIIPER](../upstream/VIIPER/README.md) retain their own source, build files and license notices.

## How Studio changes the build

1. [The integrity check](../tools/verify-upstream.ps1) compares the Git index to the recorded trees and checks for local changes and extra files.
2. [The engine build](../relay/build-engine.ps1) exports each verified tree into `.build/rust-ui/go/sources`. It supplies SDL headers, the SDL library and generated embed inputs there. It creates physical directories for the additional Go packages so tests have working directories.
3. Files in [relay/overlay](../relay/overlay/) mirror their virtual package paths. Go sees the replacement and additional files through its `-overlay` flag and selects the headless Studio adapters through `-tags=studio`. The [SISR overlay](../relay/overlay/SISR/) supplies the C shared-library entry point, snapshots, device rebinding and feedback handling. The [VIIPER overlay](../relay/overlay/VIIPER/) supplies the embedded transport, controller reports and input stream tests.
4. Eight package tests run before the DLL is built with `-trimpath` and version-control stamping disabled. Studio checks the resulting DLL against the expected SHA-256 before installing it. The upstream check runs again on exit.

The generated map contains absolute paths specific to each checkout. It is rebuilt locally and excluded from Git. No runtime patching of upstream executables is needed.

## Reviewing an update

Run these commands at the project root. Each tree ID should match its row in the table.

```powershell
git rev-parse HEAD:upstream/SISR
git rev-parse HEAD:upstream/VIIPER
git submodule status
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\verify-upstream.ps1
```

To compare a replacement with the original, use `git diff --no-index upstream/SISR/input/device.go relay/overlay/SISR/input/device.go`. Exit code 1 means the files differ. During an upstream upgrade, review the overlays against the new source before changing the pins and rebuilding. Keep all Studio-specific edits outside the two upstream directories.
