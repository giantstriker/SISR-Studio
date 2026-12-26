# SISR Studio 源码导航

以 R4 功能为基线。本次整理调整 Rust 模块边界，不更改手柄协议、屏蔽策略或用户配置。旧版开发文档中的设备范围和规划可能已经变化，查找当前实现请从下表进入。

## 常改功能

| 需求 | 入口 | 继续跟踪 |
|---|---|---|
| 应用启动、主循环、窗口退出 | `src/main.rs` | `startup_cycle.rs`、`cli.rs`、`diagnostic.rs` |
| 页面绘制、点击与菜单 | `src/desktop.rs` | `desktop/*_view.rs` 绘制，`desktop/actions.rs` 分派操作 |
| 配置选择、删除、备份 | `src/desktop/layout_actions.rs` | `desktop/backup_lists.rs`、`snapshot_panes.rs`、`src/catalog/` |
| 映射编辑、动作集与历史记录 | `src/profile.rs` | `edit.rs`、`advanced.rs`、`sets.rs`、`timeline.rs`、`vdf.rs` |
| PS 和 NS 型号菜单 | `src/desktop/ps_model.rs` | `src/ps.rs`、`mode_switch.rs`、`engine.rs` |
| Steam 配置同步 | `src/steam.rs` | `steam/transport.rs` 管理本机通信，`steam/controller.rs` 比较型号，`steam/mirror.rs` 管理实体布局副本 |
| Steam 客户端脚本 | `src/steam_input.js` | 由 `steam/transport.rs` 嵌入，发布检查也引用此路径 |
| 驱动检测和组件安装 | `src/desktop/components.rs` | `src/hid/switcher.rs`、`Switcher/`、`GIH/` |
| 陀螺仪、触摸与摇杆 | `src/motion_ms.rs` | `motion_ms/`、`hid/touch.rs`、`stick.rs` |
| 界面自动化 | `src/smoke.rs` | 由主程序的 `--smoke` 分支调用，`tools/qa/verify-portable.py` 在临时目录验证发布包 |

表内省略的 Rust 文件路径以 `src/` 或同一行的模块目录为基准。

## 手柄路径

- 输入采集由 `src/hid/winusb.rs` 管理。GIH 路径使用 `usb_transport.rs`，HidHide 路径使用 `native_hid.rs`。中转状态与振动队列位于 `mapped.rs`，中转程序在 `tools/mapped-output/`。
- 游戏可见的虚拟输出由 `src/engine.rs` 调用 Go 引擎。会话和模式切换在 `relay/overlay/SISR/cli/cmd/sisr/`，虚拟 USB 设备实现在 `relay/overlay/VIIPER/device/`。
- 振动测试的按钮在 `src/desktop/rumble.rs`，发包在 `src/hid/motors.rs`。游戏或网页自行发包。两条路径从虚拟设备收到报告后共用 `relay/overlay/SISR/input/viiperdevice/studio_rumble.go`、`src/engine.rs`、`src/rumble.rs` 和 `src/pads.rs`。写入确认不能证明实际振感。
- `relay/overlay/` 存放本项目对上游的覆盖文件。上游版本由 `tools/verify-upstream.ps1` 校验。不要将生成的 DLL 当作源文件修改。

## 构建与边界

| 目录或脚本 | 用途 |
|---|---|
| `build-rust.ps1`、`Cargo.toml`、`Cargo.lock` | Rust 构建与依赖锁定 |
| `relay/build-engine.ps1`、`upstream/go.work` | Go 引擎构建与工作区 |
| `Switcher/`、`GIH/`、`tools/cli/` | Windows 切换助手、驱动相关工程、命令行入口 |
| `installer/`、`uninstaller/` | 安装和卸载工程，当前原生入口为 setup.rs、uninstall.rs |
| `assets/`、`templates/`、`examples/`、`Licenses/` | 界面资源、内置模板、示例和许可 |
| `tools/qa/`、`verify-release.ps1` | 回归测试与发布检查 |
| `Data/`、`Backups/`、`Exports/` | 用户数据，独立保存 |
| `Engine/`、`Drivers/`、`.build/`、`target/` | 运行依赖、本地工具链、编译缓存 |
| `dist/`、`releases/`、`verification/` | 发布产物和验证输出 |

在已有依赖、工具链和 Git 上游目录的项目根目录执行下列命令。需要重建引擎时先核对 DLL 哈希和 `src/engine.rs` 中的固定值。测试和正式发布分开执行。

```powershell
./tools/verify-upstream.ps1
./build-rust.ps1 -Tests
```

## 导出项目源码

```powershell
python tools/source_snapshot.py ./outputs/SISR-source.zip
```

导出只包含项目维护的源码、脚本、资源、文档和 `upstream/go.work`。不包含 Git 元数据、上游源码树、本地 SDK、签名材料、驱动包、运行库、个人配置、日志和编译结果。用于审阅、交接或在匹配的原工程上恢复修改。独立解压后不能直接构建。上游依赖与构建准备参见 [上游说明](upstream.md) 和 [构建说明](BUILD.zh-CN.md)。
