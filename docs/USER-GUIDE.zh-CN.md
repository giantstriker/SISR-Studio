# SISR Studio 使用手册

[English](USER-GUIDE.md) · [项目首页](../README.zh-CN.md) · [下载最新版](https://github.com/giantstriker/SISR-Studio/releases/latest)

## 首次使用

1. 在 64 位 Windows 上运行 `SISR-Studio-Setup-win-x64.exe`，或完整解压便携版。用 USB 或蓝牙连接手柄。
2. 将 `SISR Studio.exe` 作为非 Steam 游戏添加到 Steam 库，为它启用 Steam Input。启动选项留空，从库中启动 Studio。
3. 在「组件管理」启用「Steam 布局同步」。这会开启 Steam 本地调试。若提示重启 Steam，重启后从库中重新打开 Studio。

## 选模式，改一个键

- **Steam 游戏模式**　从 Steam 启动游戏，修改该游戏的布局。
- **全局模式**　适合桌面、非 Steam 游戏或需要虚拟手柄的游戏。确认 USB/IP 已就绪，选择游戏支持的输出类型，保持 Studio 运行。

**试着输入空格**　在全局模式下打开或创建布局，开启映射。把手柄的 A 或 × 键设为「普通按压 → 键盘 → 空格」。按 **Ctrl + S** 应用到 Steam，打开记事本，按该键应能输入空格。要还原，回到 Studio 按 **Ctrl + Z**，再按 **Ctrl + S**。

## 常用功能

| 想做什么 | 怎么设置 |
| --- | --- |
| 一键多用 | 给普通按压、双击和长按分别绑定指令。连续动作可用宏添加按键和延迟。 |
| 临时改变摇杆功能 | 开启「模式切换」，选激活键和目标模式，再设置备用映射。松开激活键后恢复。 |
| 切换整套按键 | 为步行和驾驶分别创建操作集。绑定切换键，或让操作集随光标显示和隐藏自动切换。 |
| 体感瞄准 | 选「陀螺仪转鼠标」和「按住时开启」，指定启动键。漂移时平放手柄，静止校准 3 秒。 |
| 游戏内改键 | 开启游戏内浮窗，默认按 **Ctrl + Alt + M** 呼出或收起。自定义游戏需先在全局模式下添加游戏主程序并关联布局。 |
| 找回旧布局 | 在「配置备份」中备份当前布局，需要时从历史记录恢复。 |

## 常见问题

- **鼠标被锁住**　按映射快捷键暂停，再按一次恢复。默认 **Ctrl + Alt + F10**，以实际设置为准。
- **按一次触发两次**　在「手柄访问」试用 HidHide。支持的有线手柄也可用 GIH。取消屏蔽时选「恢复直接访问」。
- **HidHide 未就绪或恢复未确认**　备份布局，退出 Studio，在原目录重装最新版，再试「恢复直接访问」。

[构建与打包](https://github.com/giantstriker/SISR-Studio/blob/v0.3.1-beta/docs/USER-GUIDE.zh-CN.md#development) · [许可与鸣谢](../Licenses/Studio.txt)
