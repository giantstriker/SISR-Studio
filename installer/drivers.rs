//! Driver repair and recovery. A registered service is not proof that the
//! device is usable. Never remove an existing driver to bootstrap a restore.
use super::*;
use driver_status::State;

pub(super) fn has_journal() -> Result<bool, String> {
    let mut key = null_mut();
    match unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            wide(r"SOFTWARE\SISR Studio\Recovery").as_ptr(),
            0,
            1,
            &mut key,
        )
    } {
        2 | 3 => return Ok(false),
        0 => (),
        e => return Err(format!("无法检查手柄恢复记录（{e}）。")),
    }
    let mut size = 0;
    let rc = unsafe {
        let result = RegQueryValueExW(
            key,
            wide("HidHide.v1").as_ptr(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut size,
        );
        RegCloseKey(key);
        result
    };
    match rc {
        0 => Ok(true), // Only the recovery helper can validate or clear it.
        2 | 3 => Ok(false),
        e => Err(format!("无法读取手柄恢复记录（{e}）。")),
    }
}

fn needs_action(label: &str, state: State, requested: bool) -> Result<bool, String> {
    match state {
        State::Unknown => Err(format!(
            "无法核实 {label} 驱动状态，请检查 Windows 权限后重试。"
        )),
        State::Restart => Err(format!("{label} 正等待 Windows 完成驱动卸载。请重启电脑后重新运行安装包。")),
        State::Ready => Ok(requested),
        State::Missing | State::Incomplete => Ok(true),
    }
}

fn driver_gate(target: &Path) -> Result<driver_support::DriverGate, String> {
    studio_exit::ensure_idle(target)?;
    studio_exit::ensure_helpers_idle(target)?;
    driver_support::DriverGate::acquire()
}

fn verify(label: &str, reboot: bool, probe: fn() -> State) -> Result<bool, String> {
    if reboot {
        return Ok(true);
    }
    for _ in 0..25 {
        if probe() == State::Ready {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Err(format!(
        "{label} 安装程序已退出，但驱动仍不可用。请重启 Windows 后重新运行安装包。"
    ))
}

fn hidhide(
    report: &Reporter,
    stage: &Path,
    target: &Path,
    repair: bool,
    rescue: bool,
) -> Result<bool, String> {
    if !needs_action("HidHide", driver_status::hidhide(), repair)? {
        return Ok(false);
    }
    let _guard = driver_gate(target)?;
    report.step(if rescue {
        Step::RepairAccess
    } else {
        Step::HidHide
    });
    let codes = driver_support::hidhide_products()?;
    let code = match codes.as_slice() {
        [] => run_hidden(
            &stage.join("Drivers/HidHide-1.5.230-x64.exe"),
            &["/exenoui", "/qn", "/norestart"],
        ),
        // Repair the registered product in place. Removing it first can
        // strand a lease, lose other apps' settings, or downgrade a new MSI.
        [id] => run_hidden(
            &system_dir().join("msiexec.exe"),
            &["/fomus", id, "/qn", "/norestart"],
        ),
        _ => return Err("存在多个 HidHide 安装记录，请先在 Windows 设置中检查。".into()),
    };
    verify(
        "HidHide",
        driver_exit("HidHide 安装", code, true)?,
        driver_status::hidhide,
    )
}

fn usbip(report: &Reporter, stage: &Path, target: &Path, repair: bool) -> Result<bool, String> {
    if !needs_action("USB/IP", driver_status::usbip(), repair)? {
        return Ok(false);
    }
    let _guard = driver_gate(target)?;
    report.step(Step::UsbIp);
    let old = usbip::usbip_uninstaller()?;
    let mut args = vec![
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/RESTARTEXITCODE=3010",
    ];
    let location;
    if let Some(old) = old {
        let dir = old.parent().ok_or("USB/IP 安装目录无效")?;
        check_path(dir)?;
        existing(&old, false)?;
        location = format!("/DIR={}", dir.display());
        args.push(&location);
        if repair {
            driver_exit(
                "旧版 USB/IP 卸载",
                run_hidden(&old, &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]),
                false,
            )?;
        }
    } else if driver_status::usbip() != State::Missing {
        return Err(
            "USB/IP 服务存在但缺少可核实的安装记录。已保留原驱动，请在 Windows 中检查。".into(),
        );
    }
    if driver_status::usbip() == State::Restart {
        return Err("USB/IP 卸载尚未完成。请重启电脑后重新运行安装包。".into());
    }
    let code = run_hidden(&stage.join("Drivers/USBip-0.9.8.1-x64.exe"), &args);
    if code != 3010 {
        driver_exit("USB/IP 安装", code, false)?;
    }
    verify("USB/IP", code == 3010, driver_status::usbip)
}

#[derive(Default)]
pub(super) struct Preparation {
    repaired: bool,
    reboot: bool,
}

impl Preparation {
    fn restore(
        &mut self,
        mut restore: impl FnMut() -> i32,
        missing: impl FnOnce() -> Result<bool, String>,
        repair: impl FnOnce() -> Result<bool, String>,
    ) -> Result<i32, String> {
        let rc = restore();
        // Exit 4 means busy. Never attempt installation on lock contention,
        // other driver failures, or when no machine recovery record exists.
        if rc != 3 || !missing()? {
            return Ok(rc);
        }
        self.reboot = repair()?;
        self.repaired = true;
        if self.reboot {
            return Err("HidHide 已安装，但需重启 Windows 才能恢复手柄。已保留原程序和恢复记录，请重启后再次安装。".into());
        }
        Ok(restore())
    }

    pub(super) fn recover(
        &mut self,
        report: &Reporter,
        target: &Path,
        stage: &Path,
    ) -> Result<(), String> {
        report.step(Step::Restore);
        recover_existing(target, stage, |helper| {
            self.restore(
                || run_hidden(helper, &["--restore-if-idle"]),
                || {
                    Ok(has_journal()?
                        && matches!(driver_status::hidhide(), State::Missing | State::Incomplete))
                },
                || hidhide(report, stage, target, false, true),
            )
        })?;
        if has_journal()? {
            return Err("手柄恢复记录仍在使用，已保留原程序，请退出其他手柄会话再重试。".into());
        }
        Ok(())
    }

    pub(super) fn install(
        self,
        report: &Reporter,
        stage: &Path,
        target: &Path,
        repair: Drivers,
    ) -> Result<bool, String> {
        report.step(Step::Drivers);
        let mut reboot = self.reboot;
        if self.repaired {
            verify("HidHide", false, driver_status::hidhide)?;
        } else {
            reboot |= hidhide(report, stage, target, repair.hidhide, false)?;
        }
        reboot |= usbip(report, stage, target, repair.usbip)?;
        Ok(reboot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_service_and_missing_msi_cannot_skip_driver_setup() {
        for s in [State::Missing, State::Incomplete] {
            assert_eq!(needs_action("HidHide", s, false), Ok(true));
            assert_eq!(needs_action("USB/IP", s, false), Ok(true));
        }
        assert_eq!(needs_action("HidHide", State::Ready, false), Ok(false));
        assert_eq!(needs_action("USB/IP", State::Ready, true), Ok(true));
        assert!(needs_action("USB/IP", State::Unknown, true).is_err());
        for repair in [true, false] {
            assert!(needs_action("USB/IP", State::Restart, repair).unwrap_err().contains("重启"));
        }
    }

    #[test]
    fn pending_journal_gets_exactly_one_repair_and_must_pass_second_restore() {
        for result in [0, 3, 4, 7] {
            let mut responses = [3, result].into_iter();
            let mut p = Preparation::default();
            let rc = p.restore(|| responses.next().unwrap(), || Ok(true), || Ok(false));
            assert_eq!(rc, Ok(result));
            assert!(p.repaired && !p.reboot);
            assert!(responses.next().is_none());
        }
    }

    #[test]
    fn no_driver_write_on_busy_normal_or_unrelated_restore() {
        for result in [0, 1, 2, 3, 4, 5, 6, 7, -1] {
            let mut p = Preparation::default();
            let rc = p.restore(
                || result,
                || {
                    assert_eq!(result, 3);
                    Ok(false)
                },
                || panic!("unexpected repair"),
            );
            assert_eq!(rc, Ok(result));
            assert!(!p.repaired);
        }
    }

    #[test]
    fn reboot_or_failed_rescue_keeps_the_recovery_barrier() {
        for result in [Ok(true), Err("1603".to_owned())] {
            let mut p = Preparation::default();
            let mut calls = 0;
            assert!(
                p.restore(
                    || {
                        calls += 1;
                        3
                    },
                    || Ok(true),
                    || result
                )
                .is_err()
            );
            assert_eq!(calls, 1);
        }
        assert!(verify("HidHide", true, || panic!()).unwrap());
        assert!(!verify("USB/IP", false, || State::Ready).unwrap());
    }
}
