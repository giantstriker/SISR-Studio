# Steam 启动的 WinUSB 诊断

[开发规范、目标与错误路线清单](DEVELOPMENT.zh-CN.md)

使用 USB DS4（054C:09CC）、Steam 已有的 Studio 快捷方式和 gamepad.vdf。Studio 控制进程发起接管，Steam 启动的同目录 Studio 进程打开 WinUSB，执行本地布局并将映射后的状态交给 GIH.Mapped。命名管道只交换布局、会话信息和结果。Steam 进程没有接收原始 DS4 报告。此次未使用 HidHide。

## 结果

第三次测试出现两只 Xbox。为此，映射输出改为每次会话分配回环端口，USB/IP 服务只接受一次导入。诊断还会检查新增 XInput 槽位数量。因缺少第二次导入的来源记录，尚不能断言是哪一个程序导致重复。

| 修复后轮次 | Studio 处理报告 | XInput 最大数量 | WM_INPUT 虚拟消息 | 结论 |
| --- | ---: | ---: | ---: | --- |
| 1 | 22,003 | 1 | 9,912 | 外部检查通过 |
| 2 | 38,037 | 1 | 16,737 | 外部检查通过 |
| 3 | 18,041 | 1 | 0 | Steam 重启，虚拟消息未通过 |
| 4 | 21,023 | 1 | 0 | 接管前也未收到实体消息 |
| 5 | 18,019 | 1 | 0 | 前台仍无消息，恢复时两种设备短暂并存 |
| 6 | 19,002 | 1 | 0 | 新版恢复未观察到并存，虚拟 HID 读取通过，消息检查未通过 |

第 1 轮的监测程序在第 2 轮启动时仍在运行。第 1 轮的报告按第 2 轮的第一条采样时间 21:22:35.735 截止，保留了第 1 轮完整恢复窗口。原始日志保留不变。

第 6 轮 Steam 日志记录采集进程 36120，测后 Steam 主进程已退出，退出原因未确认。独立程序的 19 次虚拟 HID 读取各收到 15 字节，19 次 XInput 采样期间未见实体 Raw Input 路径。随后在 Steam 未运行时执行 10 秒本地对照，处理 10,207 份报告，监听器恢复收到每秒约 470 至 480 条虚拟消息。此对照不能确定 Steam 中的具体原因。

稳定输出时，Raw Input 设备枚举没有实体 DS4 路径。XInput 包序号有变化，DirectInput、Windows.Gaming.Input、GameInput、WinMM 的稳定采样均识别虚拟 Xbox。只读和读写重开 WinUSB 在第 2 轮均返回拒绝访问。Windows 仍可通过 PnP 枚举物理 USB 设备。各轮结束都恢复 HidUsb。没有记录到真人按键，叉键和圆圈键交换由单独的模拟报告回环验证。

第 5 轮的两种设备并存发生在驱动已恢复为 HidUsb 之后，虚拟槽位的包序号停在 8469。已增加虚拟输出退出后的槽位检查，使用超时限制避免永久阻塞恢复。

独立验证要求虚拟 WM_INPUT 消息持续到达。没有收到任何消息无法证明输入隔离，后四次没有通过此项。没有在虚幻引擎游戏中验证，也没有验证系统服务或驱动级读取。详细数据见[采样摘要](../verification/rust/steam-live.json)。

## 先启动采集进程的冷启动测试

Steam 日志记录 21:32:53 启动 Studio 进程 34420。切换工具在 21:32:55 开始接管。等待 Steam 登录期间手柄保持原生 HID，因此那段时间没有截流。

WinUSB 模式的 34 次采样中，实体 DS4 的 Raw Input 路径数始终为 0。20 次读取虚拟 Xbox HID 获得 15 字节报告。停止输出后，Windows 未及时移除测试设备，命令返回失败并恢复了原生 HID。恢复后有 6 次采样同时检测到实体和虚拟设备。独立消息检测没有确认 Xbox 的 WM_INPUT 投递。

清理后 XInput 槽位已消失，Raw Input 仍枚举到 USB/IP Xbox HID 接口。USB/IP 导入清单为空。Windows 记录 PNP_VetoOutstandingOpen，清理返回 3010。没有自动重启电脑。新版同时检查 XInput 和 USB/IP Xbox HID，检测到残留时拒绝再创建手柄。详见[冷启动记录](../verification/rust/steam-preflight.json)。

## USB/IP 端口释放修订

目前测试机仍有一个残留接口，不能再次挂载虚拟手柄。修订版在输出开始前从本机 USB/IP 驱动读取映射记录，核对本机地址、服务端口、总线设备编号及 Xbox 型号。退出时先复核端口、位置哈希和设备属性，再对同一端口请求断开。端口已变化、记录重复或范围错误时不发出断开请求。该流程不清理历史设备，也不影响其他导入记录。

使用的接口来自 [USB/IP Windows 0.9.8.1 驱动头文件](https://github.com/vadimgrn/usbip-win2/blob/v.0.9.8.1/include/usbip/vhci.h)。本机已通过只读清单检查，当前导入数为 0。带设备的断开以及退出后的系统枚举仍需在重启后实测。命令行会分别检查进程退出状态和虚拟手柄移除情况。

## 重跑

关闭 Studio，保持 Steam 登录。准备 .NET 8、Python、PowerShell 7、项目构建工具和 [Microsoft.GameInput](https://www.nuget.org/packages/Microsoft.GameInput/4.1.327) 包内 native/include/v0 头文件。在项目根目录运行以下命令。操作会临时切换实体手柄驱动，可能出现管理员确认。

~~~powershell
python tools/qa/test-steam-map.py --include "解压目录/native/include/v0" --seconds 24 --confirm-switch --panel
~~~

去掉 --panel 可后台运行。监测文件写入 .build/test-*，包含本机设备路径。脚本失败后先用 sisr.exe status 和 check 确认恢复状态。

### Raw Input 输出前检查

WinUSB 收到有效首帧后，Studio 在创建映射输出前、创建后和发送期间每隔约 100 毫秒查询当前桌面的 Raw Input 设备。若仍有 054C/09CC 或清单读取失败，当前输出流程会返回错误。相同型号的另一只手柄也会触发保护。轮询无法保证捕获两次检查之间的短暂变化，也不限制其他进程的设备枚举权限。

验收脚本的 transition_physical_samples 单独记录驱动配置已变但尚未启动或停止时仍有物理路径的样本。protected_windows 统计 WinUSB 已启动区间内完整的 Raw Input 窗口。button_presses 为外部监听器观察到的 XInput 按下事件数，零次时不能确认实体按键映射。非零也需要与人工按键顺序对照。
