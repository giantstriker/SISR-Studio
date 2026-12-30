use super::*;

#[test]
fn package_version_follows_the_release_channel() {
    assert_eq!(version::display("1.0.0"), "1.0.0");
    assert_eq!(version::display("0.3.1-beta"), "0.3.1 Beta");
    assert_eq!(version::display("0.4.0-rc.2"), "0.4.0 RC 2");
    assert!(setup_label().ends_with(&version::display(version())));
}

#[test]
fn windows_fit_the_work_area_including_mixed_dpi_desktops() {
    for (width, height, dpi) in [
        (1920, 1032, 96),
        (1366, 728, 168),
        (960, 540, 144),
        (3840, 2080, 192),
    ] {
        let area = RECT {
            left: -width,
            top: -60,
            right: 0,
            bottom: height - 60,
        };
        let (rect, d) = host::fit(area, dpi, None);
        assert!(rect.left >= area.left && rect.top >= area.top);
        assert!(rect.right <= area.right && rect.bottom <= area.bottom);
        assert!(d <= dpi);
    }
}

fn reveal(h: HWND, step: Step) -> Reporter {
    let (job, report) = flow::pair(h);
    alter(|u| {
        u.job = Some(job);
        u.view.page = Page::Installing;
        u.view.step = step;
    });
    host::layout(h, 0);
    report
}

fn command(h: HWND, id: i32) {
    unsafe {
        SendMessageW(h, 0x111, id as usize, item(h, id) as isize);
    }
}

#[test]
fn native_setup_keeps_choices_and_retries_in_one_window() {
    let root = std::env::temp_dir().join(unique_name());
    let h = host::create(Plan::new(root.clone()), 96);
    assert!(!h.is_null());
    // No driver or package is ever launched by this test. The real controls
    // are created hidden; use an invalid path to exercise initial validation.
    assert_eq!(unsafe { IsWindowVisible(h) }, 0);
    assert_eq!(native::text(h), format!("SISR Studio {}", setup_label()));
    assert!(item(h, 108).is_null()); // removed automatic Steam checkbox
    assert!(view().plan.desktop);
    assert_eq!(view().plan.drivers, Drivers::default());
    command(h, DESKTOP);
    command(h, REPAIR);
    command(h, HID);
    assert!(view().repair.hidhide);
    command(h, BACK);
    assert_eq!(view().plan.drivers, Drivers::default());
    command(h, REPAIR);
    command(h, USB);
    command(h, ACTION);
    assert_eq!(
        view().plan.drivers,
        Drivers {
            hidhide: false,
            usbip: true
        }
    );
    assert!(!view().plan.desktop);
    set_text(item(h, DIR), "   ");
    command(h, ACTION);
    assert!(view().error && matches!(view().page, Page::Ready));
    set_text(item(h, DIR), &root.to_string_lossy());
    let worker = reveal(h, Step::Unpack);
    worker.step(Step::Files);
    update(h);
    assert_eq!(view().step, Step::Files);
    command(h, CLOSE);
    assert!(matches!(view().page, Page::Installing));
    worker.send(Update::Finished(Err("目录正在使用，请稍后重试。".into())));
    update(h);
    assert!(matches!(view().page, Page::Failed));
    assert!(text(item(h, NOTICE)).contains("目录正在使用"));
    command(h, BACK);
    assert!(!view().plan.desktop);
    assert!(view().plan.drivers.usbip);
    assert_eq!(text(item(h, DIR)), root.to_string_lossy());
    assert!(!root.exists());
    unsafe {
        DestroyWindow(h);
    }
}

#[test]
fn handoff_copies_only_the_exact_requested_field_and_never_opens_steam() {
    let plan = Plan::new(PathBuf::from(r"D:\手柄与游戏\My Apps\SISR Studio"));
    let h = host::create(plan.clone(), 96);
    assert!(!h.is_null());
    copy_field(h, COPY_PATH, |_, _| panic!("copy before completion"));
    let worker = reveal(h, Step::Finish);
    worker.send(Update::Finished(Ok(Installed {
        reboot: true,
        shortcuts_missing: true,
        registration_missing: true,
    })));
    update(h);
    let Page::Done(info) = view().page else {
        panic!("missing hand-off");
    };
    assert!(
        info.note().contains("Uninstall.exe")
            && info.note().contains("重启")
            && info.note().contains("快捷方式")
    );
    assert_eq!(
        text(item(h, TARGET)),
        r"D:\手柄与游戏\My Apps\SISR Studio\SISR Studio.exe"
    );
    for (id, expected) in [(COPY_PATH, plan.target())] {
        let mut actual = String::new();
        copy_field(h, id, |_, s| {
            actual = s.to_owned();
            true
        });
        assert_eq!(actual, expected);
        assert!(!view().error);
        copy_field(h, id, |_, _| false);
        assert!(view().error);
    }
    assert_eq!(text(item(h, ACTION)), "完成");
    assert!(!view().fields().iter().any(|w| w.id == REPAIR));
    command(h, ACTION);
}

fn wait_until(mut f: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    while !f() {
        assert!(start.elapsed().as_secs() < 4, "worker did not answer");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn inline_answer_is_one_shot_and_wait_cancellation_wins_before_commit() {
    for (legacy, allow, wait_step) in [
        (false, true, Step::Waiting),
        (false, true, Step::Helpers),
        (false, false, Step::Waiting),
        (true, false, Step::Waiting),
    ] {
        let h = host::create(Plan::new(std::env::temp_dir().join(unique_name())), 96);
        assert!(!h.is_null());
        let report = reveal(h, Step::Inspect);
        let tx = std::thread::spawn(move || {
            let question = if legacy {
                Question::Legacy("保留旧版进程".into())
            } else {
                Question::Close("请先保存布局".into())
            };
            let accepted = report.confirm(question);
            if accepted {
                let result = report.waiting(wait_step, |cancelled| {
                    wait_until(cancelled);
                    Ok(())
                });
                assert_eq!(result, Err(studio_exit::CANCELLED.to_owned()));
            }
            report.send(Update::Finished(Err(studio_exit::CANCELLED.into())));
            accepted
        });
        wait_until(|| {
            update(h);
            matches!(view().page, Page::Ask(_))
        });
        assert!(!text(item(h, NOTICE)).is_empty());
        command(h, if allow { ACTION } else { BACK });
        if allow {
            wait_until(|| {
                update(h);
                view().step == wait_step
            });
            assert_eq!(text(item(h, BACK)), "取消等待");
            command(h, BACK);
            assert!(view().cancelling);
        }
        assert_eq!(tx.join().unwrap(), allow);
        update(h);
        assert!(matches!(view().page, Page::Ready));
        assert!(view().feedback.contains("取消"));
        unsafe {
            DestroyWindow(h);
        }
    }
}

#[test]
fn progress_never_moves_back_or_displays_a_countdown() {
    let mut last = (0, 0);
    for step in [
        Step::Unpack,
        Step::Inspect,
        Step::Waiting,
        Step::LegacyExit,
        Step::Helpers,
        Step::Restore,
        Step::Files,
        Step::Drivers,
        Step::HidHide,
        Step::UsbIp,
        Step::Finish,
    ] {
        let (stage, pct, text) = step.details();
        assert!(stage >= last.0 && pct >= last.1 && pct < 100 && stage < flow::STEPS.len());
        assert!(!text.contains("秒") && !text.contains("剩余"));
        last = (stage, pct);
    }
}

#[test]
fn all_setup_pages_fit_and_do_not_overlap_at_common_scales() {
    let mut v = View::new(Plan::new(PathBuf::new()), 96);
    for page in [
        Page::Ready,
        Page::Drivers,
        Page::Browse,
        Page::Installing,
        Page::Failed,
        Page::Ask(Question::Close(String::new())),
        Page::Ask(Question::Legacy(String::new())),
        Page::Done(Installed::default()),
    ] {
        v.page = page;
        v.step = Step::Waiting;
        let widgets = v.fields();
        for scale in [72, 96, 120, 144, 168, 192, 216] {
            let mut taken: Vec<RECT> = vec![];
            for widget in &widgets {
                assert!(IDS.contains(&widget.id));
                let [x, y, w, h] = widget.rect;
                let r = draw::rect(x, y, w, h, scale);
                assert!(
                    r.left >= 0
                        && r.top >= 0
                        && r.right <= draw::px(WIDTH, scale)
                        && r.bottom <= draw::px(HEIGHT, scale)
                );
                assert!(taken.iter().all(|o| o.right <= r.left
                    || o.left >= r.right
                    || o.bottom <= r.top
                    || o.top >= r.bottom));
                taken.push(r);
            }
        }
    }
}
