# SISR Studio 使用手册

[English](USER-GUIDE.md) · [项目首页](../README.zh-CN.md) · [下载 0.3.1 Beta](https://github.com/giantstriker/SISR-Studio/releases/tag/v0.3.1-beta)

第一次使用，准备一只手柄和 Windows 记事本。先试着**按一下手柄键，在两个字之间插入空格**。这样不用启动游戏，就能知道改键有没有生效。

[安装](#start) · [第一次改键](#map) · [选择游戏](#mode) · [保存与撤销](#sync) · [模式切换](#shift) · [宏](#macro) · [体感](#motion) · [游戏内浮窗](#panel) · [排查问题](#help) · [备份](#backup)

> **鼠标被困在屏幕一角？** 按 Studio 顶部「映射已开」旁显示的快捷键，确认状态变成「映射已关」。再次按下可恢复。默认优先使用 **Ctrl + Alt + F10**，有冲突时以顶部显示为准。点击快捷键即可重新设置。尝试鼠标区域前，建议先试一次暂停和恢复。

<a id="start"></a>
## 1. 安装并连接一只手柄

1. **安装 Studio。** 在[发布页](https://github.com/giantstriker/SISR-Studio/releases/tag/v0.3.1-beta)的 Assets 中下载 `SISR-Studio-Setup-win-x64.exe`，适用于 64 位 Windows。选择目录，点「开始安装」。使用便携版时，先将 `SISR-Studio-Portable-win-x64.zip` 完整解压到固定目录。
2. **添加到 Steam。** 在安装完成页点「复制路径」。打开 Steam，选「添加游戏 → 添加非 Steam 游戏 → 浏览」，在文件名框粘贴路径并打开，勾选 Studio 后添加。便携版直接选解压目录中的 `SISR Studio.exe`。库里已有指向同一程序的入口就不用重复添加。
3. **从 Steam 库启动。** 右键库里的 SISR Studio，打开「属性 → 控制器」，启用 Steam Input。启动选项留空即可。回到库里启动 Studio。
4. **检查连接。** 用 USB 数据线接入手柄，或先在 Windows 完成蓝牙配对。打开「按键映射」，按一下面键、推一下摇杆。手柄图跟着亮起或移动，说明 Studio 收到了输入。
5. **检查组件。** 在「组件管理」确认全局输出需要的 USB/IP 已就绪。启用「Steam 布局同步」后，Studio 才能把修改提交给 Steam。这会开启 Steam 本地调试功能。若提示重启 Steam，先保存游戏进度，再重启并从库里重新打开 Studio。

只想熟悉界面？选「设置帮助 → 先浏览或练习 → 创建练习副本」。副本可以另存，不会改动原布局或发送到 Steam。做下一节的实测时，请切回正式布局。

<a id="map"></a>
## 2. 第一次改键，按手柄输入空格

1. 右上角选「全局模式」，打开「按键映射」。目标先选 **Xbox**，确认顶部显示「映射已开」和「正在输出」。
2. 左上角选择 SISR Studio 的布局。一份布局就是一套按键安排，文件名以 `.vdf` 结尾。没有可用布局时，选「创建默认手柄映射 → 标准手柄」，取名后点「创建并应用」。已有常用布局可先[备份](#backup)。
3. 点击手柄图上的 **A** 或 **×**，在右侧选「普通按压 → 键盘 → 空格」。看一眼当前输出，确认显示空格。
4. 点「应用到 Steam」或按 **Ctrl + S**。打开记事本，输入「左右」，把光标放在两个字中间。
5. 按一次刚改的手柄键。看到「左 右」就成功了。想恢复原来的按键，回到 Studio 按 **Ctrl + Z**，再按 **Ctrl + S**。

**手里拿着 PS 手柄，为什么目标选 Xbox？** 中间的图表示你手里的手柄，供你选择按哪个键。顶部目标表示游戏收到哪种手柄。即使目标是 Xbox，你仍可把 PS 触控板映射为键盘、鼠标或 Xbox 按键。

<a id="mode"></a>
## 3. 决定这套按键在哪儿用

| 使用场景 | 选择 | 怎么验证 |
| --- | --- | --- |
| 桌面、非 Steam 游戏，或游戏只支持 Xbox 手柄 | 全局模式，保持 Studio 运行 | 先看底部实体输入和输出，再到目标程序测试 |
| 只修改一款 Steam 游戏 | 从 Steam 启动游戏，在游戏模式中选中它 | 在游戏里测试，例如用映射为空格的按键跳跃 |
| 想在 Steam 游戏里继续使用虚拟手柄 | 保留全局输出，在游戏里打开[浮窗](#panel) | 核对游戏名和布局名，避免改到桌面布局 |

**布局和操作集有什么区别？** 一份布局可以有多个操作集。例如「步行」里右扳机开火，「驾驶」里右扳机加速。在「映射总览」对照各套按键。顶部操作集菜单决定正在编辑哪一套。要在游玩时切换，可给按键绑定「切换操作集」，或用「光标状态切换」分别指定显示和隐藏鼠标时使用的操作集。

<a id="sync"></a>
### 保存、应用和撤销

| 操作 | 结果 |
| --- | --- |
| 仅保存到文件 | 更新当前文件，本次不要求 Steam 切换布局 |
| 应用到 Steam / Ctrl + S | 在正式布局主界面保存并请求 Steam 应用。点击文件名旁的状态查看结果 |
| 实时同步 | 修改正式布局后自动保存并尝试应用。切换游戏、重启 Studio 后仍生效 |
| Ctrl + Z / Ctrl + Y | 撤销或重做。手动同步时，再按 Ctrl + S 应用 |
| 清除这条绑定 | 清除当前按法的指令。若想找回原按键，请撤销或恢复备份 |

看到「文件已保存」后，还要看 Steam 是否确认，并回到游戏测试。若出现版本冲突，先保留两份修改，核对布局名和修改时间，再决定使用哪份。避免同时在两个编辑器里修改同一布局。

## 4. 常用改法

- **短按和长按做不同的事**。点同一个键，分别在「普通按压」和「长按」选指令。双击、开始按压和释放按压也可单独设置。
- **左摇杆控制移动**。点左摇杆，行为选「十字键」，将上、下、左、右依次设为 W、S、A、D。要单独设置按下摇杆的动作，点中心 L3。
- **轻触 PS 触控板输出 Xbox A**。目标选 Xbox，点「中 · 整板 → 行为 → 单一按键」，在「触摸」一行选「手柄 → A」。要用力按下才触发，把 A 放到「按下」一行并清空「触摸」。只用半边时选左区或右区。
- **一组快捷指令**。从顶部「虚拟菜单」创建菜单，再将它分配给可用的摇杆或触控板。把常用动作放进各菜单项。

<a id="shift"></a>
### 按住一个键，临时改变右摇杆

例如平时用右摇杆转视角，摸住右触控板时，向上推改为按数字 **3**。

1. 点主图右摇杆，打开右侧「模式切换」。点「激活键」，选「右触控板触摸」。点「目标模式」，选「十字键」。
2. 在手柄图外找到连着右摇杆的副图。点**副图的上方向**，选「普通按压 → 键盘 → 3」，再应用到 Steam。主图仍保留平时的转视角设置。
3. 先单独推摇杆，主图应高亮。摸住右板再推，只有对应副图的方向应高亮。松开右板后，主图恢复响应。最后在记事本或游戏里确认是否真的输出 3。

「缺少激活键」表示已有备用映射，还没有指定用哪个键启用它。旧布局只亮灯却没输出时，重新选一次激活键并应用。**高亮只反映实体输入**。扳机软拉和全拉目前共用预览阈值，中触控板作为激活键仍待更多设备验证。

<a id="macro"></a>
### 同时按下，还是依次按下？

打开「宏 / 多重绑定」。要同时按 **Ctrl + C**，点「添加同时按下」，依次选 Ctrl 和 C，再点「完成多键」。要先按 **1**、稍后再按 **2**，在同一条序列中添加 1、延迟和 2。新建的序列会同时开始，各自计算延迟。

拖动按键块可调整顺序或移到另一条序列。在空白处拖动框选，使用 **Ctrl + C / Ctrl + V** 复制粘贴。点「保存宏到布局」，再回到映射页应用。「应用设置」里的延长序列会影响所有布局，超过 1 秒的延迟可能被 Steam 改回或不执行。

<a id="motion"></a>
### 体感和鼠标

点陀螺仪，先尝试「陀螺仪转鼠标」，选择启动键和「按住时开启」，应用后按住该键转动手柄。「鼠标区域」会把指针限制在指定区域，使用前先记住顶部的暂停快捷键。

静止时指针仍在移动，可把手柄平放，点「静止校准 · 3 秒」，期间不要碰手柄。检查原始动作时先关闭 MS 曲线。在「体感检测」选择数据源，再开始采样。本页预览校准只影响预览。虚拟 Xbox 360 不提供六轴数据，检查虚拟体感时请选择支持体感的 PS 或 NS 输出。

<a id="panel"></a>
## 5. 在游戏里打开浮窗

在「应用设置 → 游戏内浮窗」开启浮窗。默认按 **Ctrl + Alt + M** 呼出或收起，点击快捷键可改。先核对左上角的游戏和布局，改完按 **Ctrl + S**。只点「返回游戏」会收起浮窗，手动同步时记得先应用。

**Steam 游戏**。游戏模式会跟随前台的 Steam 游戏。全局模式下，在已识别的 Steam 游戏里打开浮窗也可编辑该游戏的原布局。两种模式共用这份文件。回到桌面时恢复原全局布局。

**自定义游戏**。在全局模式下按以下步骤操作。

1. 在浮窗设置里选「Steam 游戏及自定义游戏 → 管理游戏 → 添加自定义游戏」。选择实际显示游戏画面的程序，注意区分启动器和游戏本体。
2. 点「关联布局」，选择已有的 Studio 布局。若不想影响桌面或别的游戏，选「创建独立副本」。共用同一文件时，改动会影响所有使用它的游戏。
3. 保持全局输出开启，切回游戏，打开浮窗选择已关联的布局。收起浮窗后游戏继续使用它，下次会记住选择。切回桌面后恢复原来的全局布局。

在桌面展开布局菜单里的游戏名，也能管理关联。移除关联会保留原文件。

<a id="help"></a>
## 6. 哪里出了问题？

| 现象 | 先试这一步 |
| --- | --- |
| 提示 HidHide 未就绪或恢复未确认 | 先保存布局，退出 Studio，用新版安装包覆盖安装到原目录。若提示重启 Windows，先重启。打开「手柄访问」，点「恢复直接访问」。无需清空手柄记录 |
| 手柄图没反应 | 只接一只手柄，换 USB 数据线，在「手柄访问」点「重新检测」 |
| 手柄图会亮，游戏没反应 | 检查顶部映射开关、游戏名和布局。确认 Steam 已应用。游戏只认 Xbox 时选 Xbox 输出，再重新启动游戏 |
| Steam 一直没确认 | 在「组件管理」检查同步是否开启，按提示重启 Steam。关闭 Steam 的布局编辑页，从库里启动 Studio 再应用 |
| 触控板能按下却无法感应触摸 | 改用 USB 数据线，检查手柄图上有没有随手指移动的触点 |
| 浮窗打不开 | 检查浮窗开关、允许的游戏范围和快捷键。让游戏处于前台，尝试无边框窗口模式 |

<a id="access"></a>
### 按一次却跳两格

游戏可能同时读到了实体和虚拟手柄。先用直接访问，出现重复输入时再到「手柄访问」尝试屏蔽。

- **HidHide** 隐藏实体手柄，Studio 通过中转手柄把输入交给 Steam。
- **GIH** 适用于受支持的有线手柄，通过 WinUSB 读取输入并中转。切换期间设备会短暂断开。
- **恢复直接访问** 撤销 Studio 设置的屏蔽。等待设备重新连接，再点「重新检测」。

<a id="rumble"></a>
### 有按键输入，手柄却不振

在「手柄振动」检查游戏振动开关和左右马达强度。全局模式下选「测试虚拟手柄回传」，亲手确认振感。若有虚拟反馈但手柄不振，记录实体型号、目标型号、连接方式和屏蔽模式。底部「查看上次错误」可以复制最近的错误信息。

<a id="backup"></a>
### 备份、恢复和卸载

先保存布局，再到「配置备份」选「备份当前布局」或「备份全部配置」。恢复时点「查看历史」，预览后选择「恢复所选布局」，核对要覆盖的文件。升级或卸载前，把备份复制到安装目录外。若启用了屏蔽，先恢复直接访问，等手柄恢复后正常退出 Studio。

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
