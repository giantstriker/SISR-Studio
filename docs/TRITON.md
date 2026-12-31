# Steam Controller 二代（Triton）后端接入记录

## 当前边界

仅提供离线 VDF v3 检查。入口为 `src/steam/triton.rs` 的 `inspect(&str) -> Result<Layout, String>`。
`src/cli.rs` 提供开发命令，`src/main.rs` 在桌面程序初始化之前处理该命令。没有注册前端入口、设备 ID、自动应用或桌面布局清空规则。不要把 Triton 加进 Gordon 的设备判定。

从仓库根目录运行以下 PowerShell 命令。将路径换成实际 Steam 目录。

```powershell
$layout = 'C:/Program Files (x86)/Steam/controller_base/chord_triton.vdf'
& ./target/release/sisr-studio.exe --cli triton-inspect $layout | ConvertFrom-Json
```

成功返回 `ok=true`、`hardware_verified=false` 与 `layout`。失败返回 `ok=false` 和 `error`，解析失败退出码为 1，参数错误为 2。命令只读取指定文件，不打开 HID、不调用 Steam、不写入布局。输出是结构摘要，不可用来重建原文件。

## 证据与字段

- 本机 Steam 自带 `controller_base/chord_triton.vdf` 是 Steam 键组合配置。已观察到 `controller_type=controller_triton` 和 `version=3`。它不能代表全部桌面及游戏布局。
- 遍历每个 `preset/group_source_bindings`，用键名关联 `group/id`，不依赖组顺序或固定编号。保留 active、inactive、modeshift 以及各组自己的 mode 和 inputs。未知来源保留名称并返回 `known_source=false`。
- 观察到 switch、button_diamond、joystick、right_joystick、dpad、left_trackpad、right_trackpad、left_trigger、right_trigger、gyro。独立十字键与触摸板的 dpad 行为分开处理。
- `back_buttons` 只列出 switch 组实际出现的通用背键名称。组合键模板只出现了 button_back_left 和 button_back_left_upper。右侧键名来自 Studio 既有通用定义，仍需游戏布局验证。
- `requires_click` 与 `gyro_ratchet_button_mask` 按组返回原始字符串，缺失为 null，显式关闭为 "0"。不推断默认值、反转规则、握持感应或摇杆电容触摸的位号。
- 现阶段拒绝其他控制器类型、未验证的 VDF 版本、重复组或操作集 ID、缺失组引用和不支持的绑定格式。该接口不校验所有 Steam 命令的可执行性。

## 拿到硬件后的接入顺序

1. 记录 USB、无线接收器的 VID/PID、接口、序列号与设备切换行为。核对 `src/physical.rs` 的唯一设备选择及 `src/steam_input.js` 的槽位配对。不能凭布局类型授权实体输入。
2. 在 Steam 中每次仅改一项并比较导出的游戏 VDF，核对四背键、截图键、左右摇杆触摸、Grip Sense、陀螺仪激活与模式切换。编辑时基于原文替换目标字段，保留未识别字段。
3. 单独验证 HID 报告格式、六轴量程和坐标、振动协议、掉线归零。检查 `src/hid/motion/sensors.rs` 与 `relay/overlay/SISR` 的虚拟输出。不要沿用一代的报文偏移、传感器唤醒指令或设备句柄。
4. 验证多手柄隔离、原生桌面映射保留、物理镜像与 PS / NS 六轴回读，再决定是否开放前端。虚拟 Xbox 360 仅验证按键及模拟轴。

自动测试位于同模块的 tests，使用合成数据，无需 Steam 或实体手柄。

## 外部源码参考范围

核对 hotuns/MotionStudio 提交 b4adeaf5dcb44d6d92a8fe001c49f9903af3b967。该版本直接读取 Triton HID，再转换为自身引擎的输入事件。源码未检出 controller_triton、group_source_bindings、gyro_ratchet_button_mask 或 VDF 文件。仅用于硬件排查，没有引入该项目代码或依赖。

- [原始 HID 报告与 IMU 恢复](https://github.com/hotuns/MotionStudio/blob/b4adeaf5dcb44d6d92a8fe001c49f9903af3b967/vendor/flexinput/crates/devices/src/steam_controller.rs)
- [实体按键、模拟轴与触摸板](https://github.com/hotuns/MotionStudio/blob/b4adeaf5dcb44d6d92a8fe001c49f9903af3b967/vendor/flexinput/crates/devices/src/steam_controller/studio.rs)
- [引擎内部输入命名](https://github.com/hotuns/MotionStudio/blob/b4adeaf5dcb44d6d92a8fe001c49f9903af3b967/src/studio/steam-controller.ts)

HID 报告位、Motion Studio 内部输入名和 Steam Input VDF 掩码分属三个接口。不要用 grip_l、grip_r 或原始报告的 LEFT_GRIP_TOUCH、RIGHT_GRIP_TOUCH 推导 VDF。优先收集同一操作集、同一陀螺仪组的 Steam 导出布局，分别只改左握把、右握把、左摇杆触摸、右摇杆触摸。对比原始组和设置，验证启停方向与多键组合，再决定是否扩展解析。
