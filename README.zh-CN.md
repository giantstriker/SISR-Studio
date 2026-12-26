# SISR Studio

[English](README.md) · **[打开使用手册](docs/USER-GUIDE.zh-CN.md)** · [下载 Windows x64 版](https://github.com/giantstriker/SISR-Studio/releases/latest)

SISR Studio 是一款 Windows 手柄映射工具。你可以用它编辑 Steam Input 布局，也可以让 Steam 库外的游戏和应用使用这些映射。

## 上游 SISR 做什么

[**Alia5/SISR**](https://github.com/Alia5/SISR) 的全称是 **Steam Input System Redirector**。Steam Input 按布局处理手柄输入，SISR 将处理后的信号转发给 [VIIPER](https://github.com/Alia5/VIIPER) 提供的虚拟手柄，系统中的应用就能读取映射后的输入。上游项目支持本机和网络转发。

## 本仓库做什么

**SISR Studio** 是面向本机使用的非官方增强分支。它把转发引擎和图形化布局编辑器集成到同一个窗口，方便你一边改映射，一边检查实际输出。

- **编辑布局**　在手柄图上设置按键、操作集和宏，调整摇杆、触控板与陀螺仪响应曲线。
- **选择输出**　直接编辑正在运行的 Steam 游戏布局，或在全局模式下输出 Xbox、PlayStation 或 Switch 虚拟手柄。
- **核对结果**　对照实体输入和虚拟输出，管理手柄可见性，测试振动，必要时恢复之前的布局。

[详细使用手册](docs/USER-GUIDE.zh-CN.md) · [源码构建与打包](docs/USER-GUIDE.zh-CN.md#development) · [GPL-3.0-only](LICENSE)
