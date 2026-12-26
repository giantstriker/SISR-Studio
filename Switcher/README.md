# GIH.Switch 独立恢复工具

此程序仅供手动试用 USB DS4 直读预览。接管期间 Windows 原生 HID 接口会暂时移除，Steam 无法从这个接口接收输入。应用恢复后可能需要重新打开控制器或重新连接设备。未签名的本地开发版本尚未实际运行切换与回退流程。

## 构建与检查

在此目录用 PowerShell 7 运行。构建需要 .NET 8 SDK。发布为 Windows x64 独立单文件，无需目标机安装 .NET。

~~~powershell
& .\build.ps1
& .\out\GIH.Switch.exe --check 2>&1 | Out-String
$LASTEXITCODE
~~~

检查只查询 Windows 设备与候选驱动，不修改驱动或注册表。仅允许一个经 PCI 控制器和真实 USB 集线器连接的 DS4 054C:09CC REV_0100；忽略经 ROOT、USB/IP 等虚拟路径连接的同型号设备。切换前检查唯一的 64 字节 HID 游戏手柄集合、容器、设备实例、PCI 位置、Microsoft 驱动和独占的参数标记。若标记与现状不一致则停止。不会下载或安装额外驱动包。

## Studio 调用约定

将 GIH.Switch.exe 放在 SISR Studio.exe 或 sisr-studio.exe 旁。Studio 创建并保留本会话手动重置事件 Local\SISR.GIH.Ready.{pid}，每次启动前复位，然后经 UAC 明确提权运行 --take <StudioPID>。只接受同一用户、登录会话和目录的 Studio 实例。第一帧有效 WinUSB 报告到达后由 Studio 触发事件。确认接口后 20 秒内未收到事件会自动回退。

接管工具持有独占管理互斥量，并在 Studio 退出或另一个管理员实例调用 --restore 时恢复。恢复前应停止读队列并关闭 WinUSB 设备。退出代码为 0 成功，1 验证或操作失败，2 未提权，3 恢复未确认，4 管理操作占用，5 首帧超时且已恢复，6 已取消。--take 在会话期间保持运行，退出代码不代表开始接管时的即时状态。

## 恢复

若 Studio 或监护进程意外终止、电脑重启或插头松脱，先接回原 USB 端口，关闭设备占用程序，再双击 GIH.Switch.exe 确认恢复，并接受 Windows 提权提示。无需先启动 Studio。工具只恢复本程序标记的设备，健康的 HidUsb 设备不重新安装驱动。若恢复未确认，保持原端口连接并检查设备管理器，勿继续反复切换。多个实体同型号设备同时接入时请先断开其他同型号设备。
