# 在 Windows x64 上构建 SISR Studio

[English](BUILD.md) · [中文使用指南](user-guide.md)

准备好 Git for Windows、PowerShell 和 Windows 自带的 `tar.exe`。请用 Git 克隆仓库，构建脚本需要读取 Git 对象来校验 SISR 和 VIIPER 的源码版本。以下命令在 PowerShell 中运行。

```powershell
git clone https://github.com/giantstriker/SISR-Studio.git
Set-Location SISR-Studio
git submodule update --init --depth 1 upstream/SISR/deps/SDL
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\verify-upstream.ps1
```

Studio 只需要 SDL 子模块中的头文件。如需检出仓库锁定的全部子模块，可运行 `git submodule update --init --depth 1`。

## 工具链

| 工具 | 已测试版本 | 安装位置或用途 |
| --- | --- | --- |
| [Rust GNU x64](https://rustup.rs/) | 1.100.1 | `.build/tools/rust/bin/rustc.exe` 或 rustup 的稳定版 GNU 工具链 |
| [Go](https://go.dev/dl/) | 1.27.5 | `.build/tools/go/bin/go.exe` 或系统 `PATH` 中的 `go.exe` |
| [w64devkit](https://github.com/skeeto/w64devkit/releases) | 2.12.1 | 解压后应能找到 `.build/tools/w64devkit/bin/gcc.exe` |
| Python 和 Pillow | 3.12、13.0 | 打包检查需要 Python，便携包界面测试还需要 Pillow |

使用 rustup 时，运行 `rustup toolchain install stable-x86_64-pc-windows-gnu`。各构建脚本会设置工具链和缓存路径，请按下文示例分别启动 PowerShell 进程。为兼容包含空格的目录，Rust 脚本会从 `R:`、`Q:`、`T:`、`U:`、`V:` 中选一个空闲盘符临时映射项目目录，完成后解除映射。

## 只构建编辑器

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build-rust.ps1 -Online -Tests
```

首次运行时，`-Online` 允许 Cargo 按锁文件下载依赖。脚本随后离线运行工作区测试并生成 `target/release/sisr-studio.exe`。这一步可在手柄引擎编译前完成。只做编译检查时可加 `-Check`，该选项不能与 `-Publish` 同用。`-Format` 会运行 `cargo fmt` 并修改源文件。

请保留 [vendor/gamepad-hidhide](../vendor/gamepad-hidhide/) 目录。Cargo 会把其中的 `gamepad_hidhide_v2` Rust 客户端静态链接进主程序。编译 Studio 无需额外的客户端 DLL、命令行工具、WDK 或内核驱动。

## 构建完整的本地发布目录

在仓库根目录依次运行以下命令。每一步成功后再执行下一步。

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\fetch-runtime.ps1 -Drivers
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\relay\build-engine.ps1 -Online
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build-rust.ps1 -Online -Tests -Publish
```

1. **准备运行库。** 下载脚本会校验预设的 SHA-256，从 SISR 的 Windows 发布包提取 SDL3，并在 `Engine` 下保存 `SDL3.dll` 和 `StudioPads.dll`，供引擎和编辑器分别管理 SDL。`-Drivers` 额外下载 USB/IP 安装器供打包，脚本不会运行安装器。
2. **编译引擎。** 构建脚本在临时目录中展开已校验的上游源码，通过 Go 的 `-overlay` 应用 [Studio 的改动](../relay/overlay/)，再运行测试并编译 `sisrcore.dll`。只有哈希与 [src/engine.rs](../src/engine.rs) 中的 `CORE` 一致时，脚本才会将 DLL 复制到 `Engine`。
3. **发布编辑器和配套文件。** `-Publish` 将主程序、运行库、资源、许可文件和 USB/IP 安装器复制到 `releases/rust/`。在仓库根目录运行 `& ".\releases\rust\SISR Studio.exe"` 即可启动。

SDL 需要 x64 Microsoft VC 14.52.37025 运行库。下载脚本默认从本机安装缓存提取 `vcruntime140.dll` 和 `vcruntime140_1.dll`。若缓存不可用，请为第一条命令添加 `-CrtDirectory`，并指定包含这两个文件的对应版本 x64 运行库目录。两个文件都会经过哈希校验并随包放在 `Engine` 中，用户运行时无需构建缓存。

工具链变化或引擎源码修改可能导致哈希变化。可用 `-StageOnly` 让引擎脚本在测试和编译后停在暂存阶段，查看 `.build/rust-ui/go/sisrcore.dll`、导出头文件 `sisrcore.h` 和脚本输出的 SHA-256。先核对源码、导出函数、依赖版本及测试结果，确认变更来源后再更新 `CORE`，并重新执行正式引擎构建和发布步骤。不要为通过校验而接受来源不明的二进制文件。

手柄视图从本机 Steam 读取图片。手柄备用 PNG、私人参考截图、个人数据和运行时二进制文件均不随 Git 仓库提供。发布包包含 [Gamepad HidHide 许可和声明](../Licenses/Gamepad-HidHide.txt)。手柄访问控制需要 Windows 已安装兼容驱动。Studio 优先使用 Gamepad HidHide v2，仅在找不到 v2 控制端点时尝试原版 HidHide。构建脚本不会下载或分发这两种驱动，也无需外部配置客户端。

依赖已缓存且 `Engine` 和 `Drivers` 文件齐全后，可运行 `.\build.cmd` 离线执行 Rust 测试并更新发布目录。修改 Go 覆盖文件后，请先单独运行 `.\relay\build-engine.ps1` 重建引擎。已有 Go 依赖缓存时可省略 `-Online`。

## 打包并检查便携版

按顺序运行两个脚本，请保留 Python 断言，不要使用 `-O`。

```powershell
python tools/qa/verify-release.py
python tools/qa/verify-portable.py
```

第一个脚本检查原生导入项、文件哈希、程序图标及 Steam 库图片，按文件清单创建 `releases/packages/SISRStudio-Win64.zip`，并写入 `verification/rust/artifacts.json`。它会检查两个原生手柄访问端点，拒绝旧版 HidHide 安装器和外部配置工具。

第二个脚本确认驱动目录只含 USB/IP 安装器，将 ZIP 解压到临时目录，再用只包含 Windows 系统目录的 `PATH` 启动程序，运行环境探测和界面测试。结果保存在 `verification/rust/`，渲染截图保存在 `verification/rendered/`。如在 `verification/reference/` 提供完整的 54 张参考图，脚本会对比其中 46 个仍由 Studio 显示的界面。其余 8 个编辑页面现由 Steam 打开。

探测结果可以显示 `Gamepad HidHide v2` 或 `HidHide 兼容模式`。脚本还会核对旧版偏好和恢复记录是否保持原样，并确认探测未创建兼容模式恢复文件。后端名称只能说明探测结果，无法证明访问规则已经生效。

常规自动化测试使用模拟手柄输入。Steam 实际输出、驱动行为、游戏兼容性和实体手柄时序仍需另行实测。

## 可选的振动回传实测

已安装 USB/IP 驱动时，可在关闭 Studio 输出并断开其他同型虚拟设备后，单独测试 NS、PS 和 Xbox 的振动回传。下列构建命令使用已缓存的 Go 依赖。

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\relay\build-engine.ps1 -StageOnly -BuildRumbleProbe
python relay/test-rumble.py --probe
```

第一步额外生成 `.build/rust-ui/go/studio-rumble-probe.exe`，不会启动探针或将它放入发布包。第二步会临时接入 Switch 2 Pro、DualShock 4、DualSense、DualSense Edge 和 Xbox 360 五种虚拟手柄，每次只接入一种，按顺序检查强弱马达事件、停转及设备释放，并检查两种 DualSense 型号的左右扳机指令。该测试验证 Windows 到 VIIPER 的反馈链路，不能单独确认实体马达是否振动。
