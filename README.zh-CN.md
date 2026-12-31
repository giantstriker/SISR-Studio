# SISR Studio

[English](README.md) · **[下载 Windows x64 版](https://github.com/giantstriker/SISR-Studio/releases/latest)** · [使用手册](docs/USER-GUIDE.zh-CN.md) · [SISR 原项目](https://github.com/Alia5/SISR)

SISR Studio 是基于 [SISR（Steam Input System Redirector）](https://github.com/Alia5/SISR) 开发的非官方 Windows 分支。你可以在手柄图上编辑 Steam Input 布局，也可以把映射后的手柄输入交给 Windows 中的虚拟手柄，供 Steam 以外的游戏和应用使用。

举个例子，你有一只 DualShock 4，游戏却只识别 Xbox 手柄。可以在全局模式下选择 **Xbox 360** 输出，让游戏接收常规按键和摇杆输入，同时把触摸板映射为地图快捷键，按住 LT 时用陀螺仪控制鼠标。最后两项取决于游戏是否允许同时使用手柄和键鼠。

## 选哪种模式？

| 使用场景 | 模式 | 工作方式 |
| --- | --- | --- |
| 从 Steam 启动游戏，想修改该游戏的按键 | **Steam 游戏模式** | 编辑该游戏的 Steam Input 布局，由 Steam 对游戏应用映射。 |
| 游戏来自其他平台、需要指定手柄型号，或想用手柄操作桌面 | **全局模式** | 保持 Steam 和 Studio 运行。Steam Input 处理布局，SISR 将手柄输出交给 VIIPER，在 Windows 中创建虚拟手柄。键盘和鼠标映射仍由 Steam Input 发送。 |

全局模式可选择的虚拟输出包括 **Xbox 360、DualShock 4、DualSense、DualSense Edge、Switch Pro 和 Switch 2 Pro**。这是游戏看到的设备型号。游戏能否识别该型号、读取体感或回传振动，取决于游戏本身和设备支持。

## 可以做什么？

| 功能 | 具体用法 |
| --- | --- |
| 编辑布局 | 在手柄图上选择按键、摇杆、扳机或触摸板，在右侧编辑绑定。可只保存本地 VDF 文件，也可应用到 Steam。 |
| 一键多用 | 为普通按压、长按、双击和组合键分配不同指令，用宏编排按键和延迟，或用虚拟菜单选择动作。 |
| 临时或整套切换 | 按住激活键，让摇杆临时变成鼠标，松开后恢复。需要同时更换多处绑定时，可为步行和驾驶分别建立操作集。 |
| 调节摇杆与体感 | 调整死区、反死区、响应曲线和扳机阈值。支持体感的手柄可设置陀螺仪瞄准，普通模式与模式切换可分别配置。 |
| 管理手柄与游戏 | 连接多个手柄时，选择由 Studio 映射的实体手柄。可为不同游戏关联布局，默认按 **Ctrl + Alt + M** 打开已启用的游戏内浮窗。 |
| 检测与排查 | 查看扳机行程、摇杆坐标和各通道的报告频率，测试左右马达。体感检测可分别查看真实、中转和虚拟手柄提供的六轴数据。 |
| 备份与恢复 | 保存布局快照，从历史记录恢复。同步前可先保留一份能正常工作的配置。 |

### 体感转鼠标和六轴转发有什么区别？

- **陀螺仪转鼠标**由 Steam Input 将转动转换为鼠标移动。即使选择虚拟 Xbox 360，也可以用这种方式瞄准。
- **六轴转发**让支持体感的虚拟 PS 或 Switch 手柄向游戏提供陀螺仪和加速度计数据。需要实体手柄提供有效数据，并启用传感器转发。虚拟 Xbox 360 没有六轴通道。

## 开始使用

1. [下载最新版](https://github.com/giantstriker/SISR-Studio/releases/latest)。安装版选择 **Setup**，便携版选择 **Portable** 并完整解压。全局虚拟手柄输出需要 USB/IP，便携版也一样。
2. 将 `SISR Studio.exe` 作为非 Steam 游戏添加到 Steam 库，为它启用 Steam Input，启动选项留空。从 Steam 库启动 Studio。
3. 在「组件管理」检查依赖。需要直接应用布局时，启用「Steam 布局同步」，这会开启 Steam 本地调试。按提示重启 Steam 后重新打开 Studio。
4. 选择模式和布局。关闭 Steam 自带的控制器布局编辑窗口，再按 **Ctrl + S** 应用。若映射影响桌面操作，默认按 **Ctrl + Alt + F10** 暂停或恢复。

更多操作见[使用手册](docs/USER-GUIDE.zh-CN.md)。

## 兼容性与注意事项

- **重复输入**：游戏可能同时收到实体和虚拟手柄输入。遇到按一次触发两次时，可在「手柄访问」中使用 HidHide。GIH 仅适用于受支持的有线设备。自定义 MS 体感曲线需要启用屏蔽模式。
- **一代 Steam Controller**：支持原生直连。为避免重复桌面操作，Studio 会备份原桌面布局，并为该手柄选择空白桌面布局。退出 Studio 后此选择仍保留，可在 Steam 中手动切回。
- **二代 Steam Controller**：目前仅提供开发用的[离线 VDF 检查接口](docs/TRITON.md)，尚未开放硬件支持。
- **回报率**：页面按实际接收或提交的报告计数，不能用来推断 USB 硬件轮询频率。未启用或没有可用数据的通道显示「—」。

## 致谢

特别感谢 **[Peter Repukat（Alia5）](https://github.com/Alia5)** 和 [SISR 原项目](https://github.com/Alia5/SISR) 的贡献者。SISR 让用户能够继续使用 Steam Input 的布局和映射能力，并把处理后的手柄输入提供给系统中的其他程序。感谢作者开源这项工作，让 Studio 能够在此基础上继续开发。

也感谢 [VIIPER](https://github.com/Alia5/VIIPER) 提供虚拟手柄模拟能力。Studio 在这些项目的基础上增加了 Windows 图形化布局编辑器、手柄访问管理、输入与体感检测、配置备份和安装维护工具。Studio 由本仓库独立维护，相关问题请提交到[本仓库的 Issues](https://github.com/giantstriker/SISR-Studio/issues)。

[GPL-3.0-only](LICENSE) · [项目与上游版权说明](Licenses/Studio.txt) · [第三方许可](Licenses/)
