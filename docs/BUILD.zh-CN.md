# SISR Studio · 开发与打包指南

[使用指南](../README.zh-CN.md) · [English](BUILD.md)

## 源码导航

| 功能 | 入口 |
| --- | --- |
| 启动、事件循环、界面自测 | `src/main.rs`、`src/smoke.rs` |
| 页面、命令、布局编辑 | `src/desktop/`、`src/profile.rs`、`src/catalog/` |
| Steam 通信与布局同步 | `src/steam.rs`、`src/steam/`、`src/steam_input.js` |
| 手柄访问与体感 | `src/hid/`、`src/motion_ms/`、`Switcher/`、`GIH/` |
| 虚拟输出和振动回传 | `src/engine.rs`、`src/rumble.rs`、`src/pads.rs`、`src/hid/motors.rs` |
| Go 引擎改动与中转程序 | `relay/overlay/`、`tools/mapped-output/` |
| 安装、卸载与验证 | `installer/`、`uninstaller/`、`tools/qa/` |

## Windows x64 构建

在包含 `Cargo.toml` 的目录执行命令。Git 仓库使用根目录，独立工程使用 `Source`。保留 Git 元数据和固定版本的上游源码，Go 改动放在 `relay/overlay/`。

准备 PowerShell 7、Git、.NET 8 SDK。将 GNU x64 Rust、Go 和 w64devkit 分别放到 `.build/tools/{rust,go,w64devkit}/bin`。发布检查使用 Python 和 Pillow。公开仓库不含本机缓存和完整运行包，新克隆还需准备 SDL 头文件、运行库和驱动安装程序。第一条子模块命令只在新克隆时执行。

~~~powershell
git submodule update --init --depth 1 upstream/SISR/deps/SDL
pwsh -File ./tools/verify-upstream.ps1
pwsh -File ./tools/fetch-runtime.ps1 -Drivers
pwsh -File ./relay/build-engine.ps1 -Online -StageOnly
pwsh -File ./tools/mapped-output/build.ps1
pwsh -File ./build-rust.ps1 -Online -Tests
~~~

引擎输出到 `.build/rust-ui/go/sisrcore.dll`。发布前核对 SHA-256 与 `src/engine.rs` 中的 `CORE`，不一致时先查明原因。缓存完整时可去掉 `-Online` 离线构建。若构建包含命令行工具，可运行 `.\sisr.exe status` 查看状态，或用 `.\sisr.exe layout .\templates\gamepad.vdf` 检查布局。

## 打包与验证

1. 准备已校验的引擎、两个辅助程序及驱动包，文件名见 `verify-release.ps1`。运行 `pwsh -File ./build-rust.ps1 -Tests -Publish`，生成目录为 `releases/rust`。
2. 将匹配版本的干净便携包解压到 `dist/SISR-Studio-Portable/`。脚本会打包整个目录，请勿混入个人布局、备份或日志。
3. 打开仓库根目录或独立工程中与 `Source` 并列的 `Packaging`。**Build.cmd** 编译和测试 Rust 程序，按现有清单更新文件并打包。**Repack.cmd** 复用已准备好的程序。两者都会覆盖 `Release` 下的同名文件。
4. 在项目根目录运行 `python tools/qa/verify-portable.py`。另行实测实体输入、模式切换与振动。运行 `python tools/source_snapshot.py outputs/SISR-source.zip` 可导出项目维护的源码，文件名须未被占用。

<a id="notices"></a>
## 许可与第三方组件

Studio 采用 [GPL-3.0-only](../LICENSE)。[SISR](../upstream/SISR/) 和 [VIIPER](../upstream/VIIPER/) 的原作者为 Peter Repukat，采用 GPL-3.0-or-later。项目分别基于 SISR `1bf4c6f` 和 VIIPER `v0.9.0`，构建时通过覆盖文件加入 Studio 改动。

Rust 依赖版本见 [Cargo.lock](../Cargo.lock)。SDL3、HIDAPI、MotionStudio、USB/IP、HidHide 与 Microsoft 运行库各自保留原许可。Steam 和 Steam Input 由 Valve 提供。分发前请查阅[许可文件](../Licenses/)与[第三方声明](BUILD.md#notices)。
