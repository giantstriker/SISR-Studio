# SISR Studio GIH 命令行

[开发规范、目标与错误路线清单](DEVELOPMENT.zh-CN.md)

在 Windows PowerShell 中进入同时包含 `sisr.exe` 和 `SISR Studio.exe` 的目录。保留同目录下的引擎和恢复工具。示例使用随包提供的 gamepad.vdf，可替换为自己的 VDF 文件路径。

## 查看状态和检查布局

```powershell
.\sisr.exe help
.\sisr.exe status
.\sisr.exe watch --seconds 10
.\sisr.exe check
$layout = (Resolve-Path '.\templates\gamepad.vdf').Path
.\sisr.exe layout "$layout"
.\sisr.exe probe
```

- `status` 输出当前状态，`watch` 连续观察 10 秒。字段 usbip_xbox_interfaces 表示仍枚举到的 USB/IP Xbox 手柄接口数。即使 xinput 为空，仍可能存在未释放的接口。值为 null 表示无法确认。接口未清空或清单不确定时，Studio 拒绝重复接管和创建输出，恢复 HID 仍然可用。设备可见或授权有效都不能单独证明其他程序无法读取输入。
- `check` 执行设备预检。`probe` 运行 Studio 诊断，返回 SDL 采样和 Steam 状态。
- `layout` 检查指定文件能否用于本地映射，不切换驱动。当前只支持单一 PS4 v3 布局中的常用 Xbox 按键、方向键、摇杆、模拟扳机和触控板分区点击。宏、长按、多套操作集、键鼠输出等不支持的活动绑定会导致布局被拒绝。

## 本地 Xbox 输出

当前版本按随包提供的 USB/IP 0.9.8.1 驱动核对临时映射的端口。若端口无法确认，输出会停止。虚拟设备未移除时先检查 status 中的 usbip_xbox_interfaces，不要重复切换。

先退出游戏，停止其他虚拟输出，解除 GIH 授权会话。以下两种测试请分别运行。

```powershell
.\sisr.exe loopback
```

`loopback` 创建临时虚拟 Xbox 手柄，模拟叉键、圆圈键和松开动作，检查 XInput 是否依次收到交换后的 B、A 和回中状态。前台应用可能收到模拟输入。该测试不验证实体 DS4 的采集和隔离效果。

**下列命令会更改设备驱动绑定，可能出现 Windows 管理员授权提示。** 按示例顺序传参，时长为 1 到 3600 秒。只连接一只支持的 USB DS4（`054C:09CC`），保持连接，并确认同目录下的 `GIH.Switch.exe` 可用。

```powershell
.\sisr.exe map --layout "$layout" --seconds 30 --confirm
```

`map` 通过 WinUSB 读取手柄，用指定布局在本地映射到虚拟 Xbox 手柄，示例运行 30 秒。Steam 将无法通过原生 HID 读取这只 DS4。此模式不调用 Steam Input。结束后检查原生 HID 是否已经恢复。如果仍绑定 WinUSB，待采集和自动恢复任务结束后再执行手动恢复。

```powershell
.\sisr.exe restore --confirm
.\sisr.exe status
```

`restore` 尝试恢复 Windows 原生 HidUsb 驱动。请确认 Steam 能再次识别手柄。异常中断时参阅[独立恢复步骤](WinUSB.zh-CN.md#手动恢复)。

## 从 Steam 库测试 WinUSB

先退出正在运行的 Studio，保持 Steam 登录。此命令先经已有 Steam 快捷方式启动无窗口的 Studio 采集进程。核实同一会话、程序路径、SteamAppId 和布局后才临时切换到 WinUSB，测试结束后恢复 HID。两个 Studio 进程通过本机命名管道交换布局和测试结果。Steam 客户端不接收原始报告，布局由 Studio 在本地处理。返回的 steam_id、reader_pid、reports 和 xinput_slot 可用于核对会话。

~~~powershell
.\sisr.exe steam-map --layout "$layout" --seconds 30 --confirm
~~~

## 使用 Steam Input

```powershell
.\sisr.exe steam
```

`steam` 通过已有的 Steam 快捷方式启动 Studio。请先恢复原生 HID，并确保 Steam 库中已有 Studio 入口。需要使用完整 Steam Input 布局时请选择这条路径。

## 脚本调用

`help` 显示文本。其他命令输出 JSON 或 NDJSON，后者每行一个 JSON 对象。PowerShell 可逐行解析监视结果。

```powershell
.\sisr.exe watch --seconds 10 | ForEach-Object { $_ | ConvertFrom-Json }
$LASTEXITCODE
```

退出码 `0` 表示命令成功，`1` 表示运行失败，`2` 表示参数无效。脚本应在运行下一条外部命令前检查 `$LASTEXITCODE`。

## 通过 Steam 启动本地映射测试

先退出 Studio，连接一只 USB DS4，保持 Steam 运行。在发布目录中任选一条命令，按提示授权切换驱动。

```powershell
.\sisr.exe steam-map --layout templates/gamepad.vdf --seconds 60 --confirm
.\sisr.exe steam-map-ns --layout templates/gamepad.vdf --seconds 60 --confirm
```

第一条输出 Xbox 360，第二条输出 NS2 Pro。Steam 负责启动 Studio，Studio 独占读取 WinUSB 并在本地解析手柄布局。Steam Input 不参与这两条命令的映射。计时结束后检查 status，确认已恢复 HID。测试期间请在游戏前台操作手柄，设备枚举成功不能保证游戏响应按键。

## 游戏运行中切换手柄类型

```powershell
.\sisr.exe steam-map-cycle --layout templates/gamepad.vdf --seconds 90 --confirm
```

此命令在同一次 WinUSB 会话内按 Xbox 360 → DualShock 4 → Xbox 360 顺序切换，每段约占总时长的三分之一，最短总时长 30 秒。切换会短暂断开旧虚拟设备，等待系统移除后再创建新设备。用右摇杆激活游戏内手柄提示。命令成功仅表示设备切换已完成，游戏图标需在前台另行确认。PS 输出使用映射后的标准手柄状态，不传递原始触控或运动数据。

## 三模式热切换实测

在游戏客户端进入可操作画面后运行以下命令。总时长至少 60 秒，建议 120 秒。

```powershell
.\sisr.exe steam-map-all --layout templates/gamepad.vdf --seconds 120 --confirm
```

四段依次为 DualShock 4、Xbox 360、Switch 2 Pro、DualShock 4。切换只重建虚拟手柄，保留 WinUSB 采集。每段轻推右摇杆，记录游戏有无响应和图标变化。输出中的 cycle_complete 表示设备切换完成。游戏是否支持各型号需要另行观察。

### 首次接管的隔离边界

从原生 HID 发起切换时，授权、设备检查以及 Windows 停止 HID 期间，原生消息仍可送达已运行的应用。切换助手临时停止所选实体 DS4，确认设备禁用且连续五次未枚举到 DS4 后才开始安装 WinUSB。停止失败则取消接管。热切换期间保持 WinUSB，恢复原生 HID 后实体信号重新可见。

需要避免游戏在接管前收到实体输入时，先启动 Studio 并完成接管，确认已开始映射后再启动游戏。退出游戏后再恢复原生 HID。异常退出导致自动恢复也会结束隔离。
