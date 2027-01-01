//! Project credits are fully local. Only explicit clicks can open a fixed source URL.
use super::*;

pub(super) const PAGE: i32 = 7;

struct Project {
    key: &'static str,
    name: &'static str,
    author: &'static str,
    role: &'static str,
    url: &'static str,
}

const UPSTREAM: &[Project] = &[
    Project {
        key: "sisr",
        name: "SISR",
        author: "Peter Repukat · Alia5",
        role: "Studio 的上游项目，将 Steam Input 映射转发到系统。",
        url: "https://github.com/Alia5/SISR",
    },
    Project {
        key: "viiper",
        name: "VIIPER",
        author: "Peter Repukat · Alia5",
        role: "通过 USB/IP 模拟 Xbox、PlayStation 和 Switch 手柄。",
        url: "https://github.com/Alia5/VIIPER",
    },
];

const COMPONENTS: &[Project] = &[
    Project {
        key: "motionstudio",
        name: "MotionStudio",
        author: "hotuns · Motion Studio",
        role: "移植了陀螺仪滤波、瞄准曲线和按键防抖算法。",
        url: "https://github.com/hotuns/MotionStudio",
    },
    Project {
        key: "sdl",
        name: "SDL3",
        author: "Sam Lantinga · SDL",
        role: "识别手柄、读取输入和传感器数据，并发送振动反馈。",
        url: "https://github.com/libsdl-org/SDL",
    },
    Project {
        key: "hidhide",
        name: "HidHide",
        author: "nefarius",
        role: "对游戏隐藏实体手柄，避免实体和虚拟手柄重复输入。",
        url: "https://github.com/nefarius/HidHide",
    },
];

fn source(key: &str) -> Option<&'static str> {
    UPSTREAM
        .iter()
        .chain(COMPONENTS)
        .find(|p| p.key == key)
        .map(|p| p.url)
}

pub(super) fn activate(key: &str) -> Result<(), String> {
    if key == "licenses" {
        return open(&crate::root().join("Licenses"));
    }
    if let Some(url) = source(key) {
        launch(Path::new(url))?;
    }
    Ok(())
}

fn source_button(f: &mut Frame, x: i32, y: i32, p: &Project) {
    let button = f.btn(
        x,
        y,
        96,
        30,
        "查看源码 ↗",
        format!("credit:{}", p.key),
        0x263d50,
    );
    button.ink = col(CYAN);
    button.font = 12;
}

pub(super) fn panel(f: &mut Frame) {
    let width = (f.w - 229).min(1000);
    let x = (f.w + 189 - width) / 2;
    let right = x + width;
    f.text(x, 58, width - 160, 30, "致谢", 20, WHITE).bold = true;
    f.text(
        x,
        87,
        width - 160,
        22,
        "感谢以下开源项目的作者和贡献者。",
        13,
        DIM,
    );
    f.btn(
        right - 136,
        68,
        136,
        30,
        "打开许可文件夹",
        "credit:licenses",
        KEY,
    );

    f.text(x, 118, width, 24, "核心项目", 12, CYAN).bold = true;
    let col_width = (width - 12) / 2;
    let card_h = ((f.h - 720) / 8 + 102).clamp(102, 124);
    for (i, p) in UPSTREAM.iter().enumerate() {
        let left = if i == 0 { x } else { right - col_width };
        let y = 147;
        f.boxy(left, y, col_width, card_h, 0x192a39).edge = col(0x2b4357);
        let name = f.text(left + 18, y + 11, col_width - 150, 26, p.name, 18, WHITE);
        name.bold = true;
        name.verbatim = true;
        f.text(left + 18, y + 37, col_width - 150, 19, p.author, 12, CYAN)
            .verbatim = true;
        source_button(f, left + col_width - 112, y + 18, p);
        f.text(
            left + 18,
            y + 58,
            col_width - 36,
            card_h - 64,
            p.role,
            13,
            INK,
        );
    }

    let top = 147 + card_h + 43;
    f.text(x, top - 29, width, 24, "输入与设备", 12, CYAN).bold = true;
    let count = COMPONENTS.len() as i32;
    let row = ((f.h - top - 79) / count).clamp(57, 76);
    f.boxy(x, top, width, row * count, SURF);
    for (i, p) in COMPONENTS.iter().enumerate() {
        let y = top + i as i32 * row;
        if i != 0 {
            f.tile(x + 18, y, width - 36, 1, EDGE);
        }
        let mid = y + row / 2;
        let name = f.text(x + 18, mid - 21, 210, 23, p.name, 14, WHITE);
        name.bold = true;
        name.verbatim = true;
        f.text(x + 18, mid + 2, 210, 18, p.author, 12, DIM).verbatim = true;
        f.text(x + 238, y + 5, width - 368, row - 10, p.role, 13, INK);
        source_button(f, right - 112, mid - 15, p);
    }
    f.text(
        x,
        top + row * count + 10,
        width,
        24,
        "Steam Input 由 Valve 提供。SISR Studio 由社区独立开发。",
        12,
        DIM,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn source_actions_only_resolve_unique_known_projects() {
        let listed: Vec<_> = UPSTREAM.iter().chain(COMPONENTS).map(|p| p.key).collect();
        assert_eq!(listed, ["sisr", "viiper", "motionstudio", "sdl", "hidhide"]);
        let mut keys = HashSet::new();
        let mut urls = HashSet::new();
        for p in UPSTREAM.iter().chain(COMPONENTS) {
            assert!(!p.name.is_empty() && !p.author.is_empty() && !p.role.is_empty());
            assert!(keys.insert(p.key) && urls.insert(p.url));
            assert!(p.url.starts_with("https://github.com/"));
            assert_eq!(source(p.key), Some(p.url));
        }
        for other in [
            "",
            "licenses",
            "gamepad-hidhide",
            "usbip",
            "slint",
            "0",
            "SISR",
            "sisr:extra",
            "https://example.org",
            "../",
        ] {
            assert_eq!(source(other), None);
        }
    }

    #[test]
    fn credits_are_visible_at_all_supported_sizes_without_scrolling() {
        for (w, h) in [
            (1120, 720),
            (1181, 739),
            (1400, 880),
            (1920, 1080),
            (3440, 1440),
        ] {
            let mut f = Frame {
                w,
                h,
                ..Default::default()
            };
            panel(&mut f);
            for t in &f.v {
                assert!(
                    t.x >= 189 && t.x + t.w <= w - 20 && t.y >= 45 && t.y + t.h <= h - 29,
                    "{}",
                    t.label
                );
            }
            let buttons: Vec<_> = f.v.iter().filter(|t| !t.action.is_empty()).collect();
            assert_eq!(buttons.len(), UPSTREAM.len() + COMPONENTS.len() + 1);
            for (i, b) in buttons.iter().enumerate() {
                let key = b.action.strip_prefix("credit:").unwrap();
                assert!(key == "licenses" || source(key).is_some());
                for a in &buttons[..i] {
                    assert_ne!(a.action, b.action);
                    assert!(
                        a.x + a.w <= b.x
                            || b.x + b.w <= a.x
                            || a.y + a.h <= b.y
                            || b.y + b.h <= a.y
                    );
                }
            }
        }
    }
}
