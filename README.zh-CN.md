# SISR Studio

[English](README.md) · [下载 Windows x64 版本](https://github.com/giantstriker/SISR-Studio/releases/latest) · [开发与打包指南](docs/BUILD.zh-CN.md)

SISR Studio 用于编辑 Steam Input 布局，并将手柄输入转发给游戏和桌面应用。项目基于 [SISR](https://github.com/Alia5/SISR) 非官方分支开发，通过 [VIIPER](https://github.com/Alia5/VIIPER) 提供虚拟 USB 手柄。

## 首次使用

1. 升级前先备份布局。安装版运行 **Setup**，便携版将 **Portable** 压缩包完整解压到可写目录。保留引擎、辅助程序和驱动目录，下载后可对照 `SHA256.txt` 校验文件。
2. 启动 Steam，先连接一只手柄。使用全局模式时，确认 Steam 库中已有 SISR Studio。首次添加快捷方式后重启 Steam，再从库中启动。
3. 选择工作模式，在「按键映射」中选好布局和操作集。先改一个按键并应用，确认生效后再调整宏序列、摇杆曲线或陀螺仪。

| 模式 | 适用场景 | 选择方式 |
| --- | --- | --- |
| 游戏模式 | 编辑正在运行的 Steam 游戏布局 | 选择目标游戏，由 Steam 处理输入。 |
| 全局模式 | 向其他应用输出虚拟手柄 | 可选 Xbox 360、DualShock 4、DualSense、DualSense Edge、Switch Pro 或 Switch 2 Pro。 |

## 输入与振动排查

- **只有某款游戏没反应。** 先试 Xbox 360。若 Windows 能识别设备，检查游戏支持的手柄类型。部分游戏只在启动时检测设备。
- **按一次触发两次。** 在「手柄访问」选择 GIH 或 HidHide 其中一种，按提示重启，检查真实手柄、中转手柄和虚拟输出手柄的状态。需要恢复直连时选择「取消屏蔽」。
- **手柄没有振动。** 在全局模式开启「游戏振动」，调高左右马达强度，点击「测试振动」。测试从虚拟手柄发起。界面显示实体写入成功后，仍需确认实际振感。部分网页和第三方工具能读按键，却没有提供振动接口。
- **布局没有生效。** 核对目标游戏、当前操作集和 Steam 连接状态，在 Steam 中确认当前布局后再应用。

## 备份与恢复

在「配置备份」点击「立即备份全部配置」，再打开备份目录确认文件。恢复时先选游戏，对照当前配置、备份和快照后选择要恢复的版本。卸载前请停止虚拟输出、取消屏蔽，确认 Windows 能识别真实手柄。

[GPL-3.0-only](LICENSE) · [第三方声明](docs/BUILD.zh-CN.md#notices)
