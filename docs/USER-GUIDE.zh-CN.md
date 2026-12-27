# SISR Studio 快速上手

[项目首页](../README.zh-CN.md) · [English](USER-GUIDE.md) · [下载最新版](https://github.com/giantstriker/SISR-Studio/releases/latest)

用 SISR Studio，你可以让手柄按键代替键盘、鼠标或另一个手柄按键。这里把一整套按键安排叫作**布局**。第一次使用，先选一个目标。

| 我想做什么 | 选哪个模式 |
| --- | --- |
| 在桌面试改键，或给非 Steam 游戏用 | **全局模式**。保持 Studio 运行，让游戏接收改过的输入。 |
| 只改一款 Steam 游戏 | **Steam 游戏模式**。把布局应用到这款游戏，其他游戏沿用各自的设置。 |

拿不准就先用全局模式。下面的练习只需要一只手柄和 Windows 记事本。

<a id="start"></a>
## 1. 安装并连接手柄

1. 在[下载页](https://github.com/giantstriker/SISR-Studio/releases/latest)展开 **Assets**，下载 **SISR-Studio-Setup-win-x64.exe**。适用于 64 位 Windows。
2. 运行安装程序，保留「添加到 Steam 库（非 Steam 游戏）」的勾选。安装完成后，登录 Steam，从库里启动 **SISR Studio**。
3. 用 USB 线连接一只手柄，或在 Windows 中完成蓝牙配对。打开「按键映射」，按一下面键、推一下摇杆。看到手柄图上的对应位置亮起或移动，就说明 Studio 收到了输入。
4. 打开「组件管理」。全局模式需要 USB/IP，缺少时按提示安装。要把布局应用到 Steam，请启用「Steam 布局同步」。这会开启 Steam 的本地调试功能，先保存游戏进度，再按提示重启 Steam 并从库里重新打开 Studio。

界面语言可在「应用设置 → 界面语言」切换。已有自定义布局的用户，建议先到「配置备份 → 立即备份全部配置」。

<details>
<summary>使用便携版，或在 Steam 库里找不到 Studio？</summary>

便携版请先完整解压 ZIP。在 Steam 库搜索 SISR Studio，确认没有已有入口，再选择「添加游戏 → 添加非 Steam 游戏 → 浏览」，选中安装或解压目录里的 `SISR Studio.exe`。在这个快捷方式的属性里，把启动选项填为 `--engine --studio-relay`，在「控制器」里启用 Steam Input，然后从库里启动。

</details>

<a id="mode"></a>
## 2. 选好要改的布局

- **全局模式**。在右上角选择「全局模式」，第一次建议选 **Xbox 360** 作为输出，等顶部显示「正在输出」。即使手里拿的是 PS 或 Switch 手柄，也可以这样选。这里决定的是游戏会认出哪种手柄。
- **Steam 游戏模式**。先从 Steam 启动目标游戏，再切回 Studio，在右上角直接选择正在运行的游戏。确认左上角显示的是这款游戏。此时全局输出会停止，属于正常现象。

打开左上角的布局菜单。想保留原设置，可以选择「创建默认手柄映射… → 标准手柄」，命名为「练习」，点「创建并应用」。记下原布局的名字，练习后就能切回去。

<a id="map"></a>
## 3. 试一次改键

**全局模式练习：用手柄输入一个空格。**

1. 进入「按键映射 → 简易布局」，点击手柄图上想改的按键，例如 A 或 ×。
2. 选择「普通按压 → 键盘 → 空格」，确认「当前输出」显示空格。
3. 按 **Ctrl+S** 应用改动。打开记事本，输入「左右」，把光标放在两个字之间。
4. 按一下刚才的手柄键。如果文字变成「左 右」，映射就生效了。

如果选的是 Steam 游戏模式，请在游戏里测试。比如游戏用空格跳跃，就进入能跳跃的场景，按刚才设置的手柄键。

<a id="sync"></a>
**改错了怎么办？** 回到 Studio 按 **Ctrl+Z** 撤销，再按 **Ctrl+S** 应用。也可以从左上角切回原布局。「清除当前指令」会移除绑定，想恢复原按键请用撤销或切回原布局。

开启「实时同步」后，编辑时会自动尝试应用。关闭后，「保存改动」只保存到本地，按 **Ctrl+S** 才会提交给 Steam。建议一次只在 Studio 或 Steam 的一个窗口里改同一套布局。

<a id="motion"></a>
## 4. 接下来可以试什么

| 想实现的效果 | 怎么设置 |
| --- | --- |
| 把一个键改成另一个手柄键 | 选中原按键，在「手柄」页点目标键。全局模式下看底部的虚拟输出是否跟着变化。 |
| 同一个键短按和长按做不同的事 | 分别点「普通按压」和「长按」，为两种按法选择不同指令。 |
| 用摇杆控制四个方向 | 点摇杆，行为选「十字键」，依次设置上、下、左、右，例如 W、S、A、D。 |
| 一次按下多个键 | 打开「宏 / 多重绑定 → 添加同时按下」，选好各键后点「完成多键 → 保存宏」，再按 Ctrl+S。 |
| 用手柄操作鼠标 | 选中按键，在「鼠标」页选左键、右键或滚轮。想移动指针，也可指定位置或移动距离。 |

<a id="help"></a>
## 5. 按了没反应，先看哪里？

- **手柄图不动**。先只连接一只手柄，重新插拔或检查蓝牙连接。在「手柄访问」点「重新检测」。
- **手柄图会动，游戏没反应**。确认选对了游戏和布局，并为对应的 Steam 库入口启用了 Steam Input。按 Ctrl+S 后切回游戏。全局模式下如果游戏只认 Xbox 手柄，先选 Xbox 360，再重开游戏。
- **Steam 没有收到改动**。确认「组件管理」里的 Steam 布局同步已启用并已重启 Steam。关闭 Steam 的布局编辑窗口，再在 Studio 里核对当前布局并应用。

<a id="access"></a>
**按一次却跳两格？** 游戏可能同时收到了实体手柄和虚拟手柄的输入。只有遇到这种情况才需要尝试屏蔽。

| 「手柄访问」里的选项 | 怎么选 |
| --- | --- |
| 取消屏蔽 | 允许游戏直接读取实体手柄。第一次使用从这里开始。 |
| HIDHIDE 屏蔽模式 | 隐藏实体手柄，由 Studio 转发输入。全局模式下出现重复输入时可先试这个。 |
| GIH 屏蔽模式 | 通过 USB 接管支持的有线手柄，再转发输入。需要切换驱动，操作期间不要拔线。 |

如果屏蔽后手柄失效，点「取消屏蔽」，等恢复完成再重新连接。使用 Steam 游戏模式时通常无需屏蔽。

<a id="rumble"></a>
**没有振动？** 在「手柄振动」打开「游戏振动」，确认马达强度不为零，再点「测试振动」。测试有反应但游戏里没有时，检查游戏自己的振动设置和手柄支持情况。

<a id="backup"></a>
**准备升级或卸载？** 先到「配置备份」点击「立即备份全部配置」，打开备份目录，把副本放在安装目录之外。若启用了屏蔽，先取消屏蔽并等设备恢复，再正常退出 Studio。

<a id="development"></a>
<details>
<summary>附录：从源码构建、打包与许可（普通用户可跳过）</summary>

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
5. 完整打包后，运行 `python tools/qa/test-offline.py verification/check-30 --rounds 30 --debug --relay-race`。使用新目录。脚本需要 Windows、项目编译工具、.NET 8 SDK、Node.js 和安装了 Pillow 的 Python。可加 `--reference <已审核的界面截图目录>` 逐轮检查便携包并比较画面。通过 `results.json` 核对完成的轮数。工具不会执行真实安装、切换驱动或写入 Steam。
6. 在 64 位 Windows 上使用 64 位 Python 运行 `python tools/qa/test-engine-abi.py --rounds 30`，检查便携包内 DLL 的离线接口、缓冲区边界与并发停止。每轮会记录测试进程的句柄数。该测试不会创建虚拟手柄。
7. 运行 `python tools/qa/verify-localization.py dist verification/languages`，用新目录接收语言切换回归结果。脚本在临时目录解压便携包，验证简体中文、英文、自定义 JSON、无效文件处理和布局数据保护。独立发布目录可用 `../Release` 替代 `dist`。

### 中转延迟回放

完成第 1 步后，在源码目录用 PowerShell 7 运行下列命令。每次指定新的结果文件。脚本不会连接实体手柄、挂载虚拟设备或改写 Steam 设置。

~~~powershell
pwsh -File ./tools/qa/test-relay-latency.ps1 -Result verification/relay.json
~~~

默认连续输入 125、250、500、1000 Hz 的模拟报告，从写入中转管道计时，直到模拟主机收到 USB/IP 报告。加 `-WaitForAck` 可逐帧等待，加 `-PacedHost` 可按输入端点声明的间隔模拟轮询。可用 `-PendingReads 4` 同时挂起四个读取请求，检查输入时序和取消请求。并发读取仅用于管道回放，与 `-PacedHost`、`-WithMotion` 分开测试。加 `-WithMotion` 会用 Python 和 Rust 测试程序，从归一化输入开始，分别测无体感、单组体感和三组体感子帧。要复测而不重新构建，可用 `-WithMotion -CargoLog <日志路径>` 指定当前源码执行 `pwsh -File ./build-rust.ps1 -Tests` 成功时的日志。用 `actual_hz` 和 `input_spacing` 检查发送端是否停顿。管道写入与主机等待有重叠，不能把两项直接相加。

P99 只统计送达的帧。还要核对超过 2 ms 的帧数、未单独收到的样本和漏掉的短按。实体手柄采样、驱动、Steam 和游戏处理时间需要在实机单独测量。

<a id="notices"></a>
## 许可与第三方组件

Studio 采用 [GPL-3.0-only](../LICENSE)。[SISR](../upstream/SISR/) 和 [VIIPER](../upstream/VIIPER/) 的原作者为 Peter Repukat，采用 GPL-3.0-or-later。项目分别基于 SISR `1bf4c6f` 和 VIIPER `v0.9.0`，构建时通过覆盖文件加入 Studio 改动。

Rust 依赖版本见 [Cargo.lock](../Cargo.lock)。SDL3、HIDAPI、MotionStudio、USB/IP、HidHide 与 Microsoft 运行库各自保留原许可。Steam 和 Steam Input 由 Valve 提供。分发前请查阅[许可文件](../Licenses/)与[第三方声明](USER-GUIDE.md#notices)。

</details>
