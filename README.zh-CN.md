# SISR Studio GIH

[源码导航与目录说明](docs/SOURCE-MAP.zh-CN.md)

[开发规范、目标与错误路线清单](docs/DEVELOPMENT.zh-CN.md)

[Steam 实机记录](docs/SteamMap-live.zh-CN.md) · [命令行调试](docs/CLI.zh-CN.md) · [手柄截流、恢复与测试说明](docs/WinUSB.zh-CN.md) · [独立恢复工具](Switcher/README.md)


[0.1.1 Alpha 更新与修复说明](docs/releases/v0.1.1-alpha.md#zh)

[English](README.md) · **简体中文** · [中文使用指南](docs/user-guide.md)

SISR Studio 是面向 Windows x64 的 Steam Input 手柄映射编辑器，也是 [Alia5/SISR](https://github.com/Alia5/SISR) 的非官方增强分支。你可以直接编辑 Steam 游戏的手柄布局，也可以让从其他平台启动的游戏接收映射后的手柄信号。

[从源码构建](docs/BUILD.zh-CN.md) · [上游与改动说明](docs/upstream.md) · [GPL-3.0 许可证](LICENSE)

## 选择使用模式

| 模式 | 编辑的布局 | 信号输出 |
| --- | --- | --- |
| 游戏模式 | 手动选择的正在运行的 Steam 游戏 | Steam Input 直接处理实体手柄，Studio 不启动虚拟手柄转发 |
| 全局模式 | Steam 库中 SISR Studio 入口的布局 | 通过 Xbox、PS 或 NS 模式输出，同一时间只使用一只虚拟手柄 |

如果你主要玩非 Steam 游戏，只需把 SISR Studio 作为非 Steam 游戏添加一次，为该入口启用 Steam Input，再从 Steam 库启动 Studio。其他游戏照常启动。实际兼容性取决于游戏支持的输入方式和设备规则。

全局模式提供 Xbox 360、DualShock 4、DualSense、DualSense Edge 和 Switch 2 Pro 五种输出。点击 PS 旁的箭头可指定型号，默认自动识别。游戏模式使用实体手柄。DualSense 和 Edge 使用 Steam 的 `controller_ps5` 类型。

实体手柄和虚拟手柄可分别使用不同的 Steam 布局。直接读取虚拟设备的程序可能收到 Steam 二次映射前的转发信号。即使 Steam 已接受布局，也请在目标程序中确认实际效果。

## 各组件的分工

| 组件 | 作用 |
| --- | --- |
| [上游 SISR](upstream/SISR/) · v0.6.2 | Steam Input System Redirector 读取 Steam Input 映射后的手柄状态，转发给 VIIPER。上游独立版还支持跨电脑转发，包括键盘和鼠标输入。 |
| [上游 VIIPER](upstream/VIIPER/) · v0.9.0 | 实现虚拟 USB 设备，包含上述五种手柄型号。它提供 USB 设备描述符和输入报告，并处理主机发回的反馈。Windows 通过 USB/IP 驱动连接虚拟设备。 |
| [Studio 引擎改动](relay/overlay/) | 构建时把 SISR 和 VIIPER 编入 `Engine/sisrcore.dll`。两者在进程内交换数据，USB/IP 仍使用本机回环连接。Studio 核验实体手柄配对，每次只保留一个虚拟输出，并将马达振动和自适应扳机反馈传给主程序。 |
| [Studio 桌面应用](src/) | 用 Rust 和 Slint 实现布局编辑、备份、手柄访问管理、输入输出预览和引擎控制。具体映射由 Steam Input 执行。 |

这个 Windows 版本在本机运行，不提供上游的跨电脑转发功能。键盘和鼠标不能作为虚拟手柄的输入源，仍可在 Steam Input 中把手柄按键映射为键鼠指令。

## 第一次使用

1. 请在此 GIH 开发目录中按[构建说明](docs/BUILD.zh-CN.md)从源码生成程序。便携版请完整解压后运行 `SISR Studio.exe`，保留同目录的运行组件。源码构建的程序位于 `releases/rust`。程序无需 .NET。
2. 连接实体手柄。实时映射需要 Steam Input，全局模式的虚拟手柄输出还需要 USB/IP 驱动。已有的 Steam 快捷方式请保留名称和编号，以免失去原布局关联。
3. 打开「配置备份」保存当前布局。想先熟悉编辑器，可以打开[示例布局](examples/demo.vdf)。
4. 在「按键映射」中点击手柄上的按键，选择触发方式和输出。开启实时同步后，修改会自动提交。关闭实时同步时，点击「应用改动」提交。避免同时在两个编辑器中修改同一份 VDF。

## 编辑与测试

- **按键与传感器**　分别设置摇杆方向、摇杆按下、触控板和陀螺仪。点击「进阶布局」可打开 Steam 原生编辑器。
- **操作集**　可以命名操作集、设置按下切换和松开返回，也可以根据光标状态切换。操作集层在 Steam 原生界面编辑。
- **宏序列**　拖动按下、抬起和延迟块调整顺序。Studio 将时间线转换为 Steam Input 的触发时序，实际执行受 Steam 支持的条件限制。
- **振动**　在「手柄振动」中分别调节左右马达，范围为 0% 至 200%。两种模式都能为操作集切换和已映射按键提供提示振动。全局模式还可回传游戏振动。游戏模式下，原生振动由游戏和 Steam 控制。
- **检查输入**　手柄图高亮表示收到了实体输入。下方两行分别显示映射预览和虚拟手柄输出。预览不能证明游戏已收到指令。

要使用自适应扳机，请在全局模式选择 DualSense 或 DualSense Edge 输出，开启游戏振动，并连接一只可识别的实体 DualSense 或 Edge。游戏需要主动发送扳机效果。马达强度滑块不调节扳机阻力。虚拟设备支持普通和增强 HID 振动，尚无用于传输高清触觉波形的 USB 音频端点。

## 单文件布局与备份

每个布局只使用一份 VDF。左上角列出当前目标的所有有效布局。选择布局或切换手柄型号时，Studio 会在当前文件中更新 Steam 的 `controller_type`，保留文件名和按键映射。旧版带 `__Xbox`、`__PS`、`__NS` 等后缀的文件各自独立，保存和删除仅影响选中的文件。导入外部文件时，先复制到目标目录再适配，外部原件保持不变。

新建的手动快照和删除备份按游戏名分目录，跳过空文件夹。清单记录每个目录对应的 Steam 位置，旧快照仍可读取。在「配置备份」中先选择目标游戏，再从右栏选择快照中的游戏和 VDF，点击「复制到左侧」即可在当前目录生成一份配置。同名时自动追加编号。「还原全部」会还原整份快照中的所有游戏。

「配置备份」分两个独立列表显示手动备份和已删除的布局。「应用设置」中的保留份数分别应用于两个列表。例如，设为 30 份时，手动备份和删除备份各保留最近 30 份，超出的旧快照移入 `Archive`。`NonStandard` 中的非规范布局原件不占用任何一类的保留份数。

## 实体手柄访问与输入限制

全局转发要求可验证的实体手柄和匹配的 Steam Input 连接。键盘录入仅用于为手柄选择键盘输出，不能用键鼠驱动虚拟手柄。连接丢失或无法确认配对时，转发可能暂停。

GIH 是实验性 HID 过滤驱动，目前只面向一只 USB 有线 DualShock 4（054C:09CC）。安装包和便携包均不含此驱动。未单独安装兼容驱动时，实体手柄输入不受限制。

先启动 Steam 并连接手柄，在「手柄访问」中启用 GIH，同意管理进程的提权请求后，核对页面是否显示限制已生效。会话期间，GIH 只允许指定的 Studio 和 Steam 进程读取手柄输入。Steam Input 继续执行映射，VIIPER 提供虚拟输出。设备身份信息仍可能被其他程序枚举。

拔出手柄或退出 Studio 前请停止会话。停止续期三秒后，驱动会解除限制。重启或重连后请重新核对状态。使用前应通过独立读取程序和游戏实测隔离效果。

## 项目结构与许可

[Rust 和 Slint 前端](src/)负责编辑布局及管理设备。[GIH](GIH/) 目录包含过滤驱动源码及策略测试。[SISR](upstream/SISR/) 和 [VIIPER](upstream/VIIPER/) 保留上游源码，分支改动通过[构建覆盖文件](relay/overlay/)接入。[构建脚本](relay/build-engine.ps1)在构建前后检查上游源码完整性。

本项目保留 SISR 提交历史，新增代码及组合应用采用 [GPL-3.0-only](LICENSE)。SISR 与 VIIPER 保留 Peter Repukat 的版权和上游 GPL-3.0-or-later 声明。其他组件见[第三方许可](docs/THIRD-PARTY.md)。本项目由社区独立维护，与 Alia5 和 Valve 没有官方隶属关系。
