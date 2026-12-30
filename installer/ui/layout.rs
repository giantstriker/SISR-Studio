use super::{draw::*, *};

pub(super) const WIDTH: i32 = 664;
pub(super) const HEIGHT: i32 = 426;
pub(super) const BAR_H: i32 = 44;
const FOOT: i32 = 358;
pub(super) const DIR: i32 = 101;
pub(super) const BROWSE: i32 = 102;
pub(super) const DESKTOP: i32 = 103;
pub(super) const ACTION: i32 = 106;
pub(super) const BACK: i32 = 107;
pub(super) const REPAIR: i32 = 110;
pub(super) const HID: i32 = 111;
pub(super) const USB: i32 = 112;
pub(super) const NOTICE: i32 = 113;
pub(super) const TARGET: i32 = 114;
pub(super) const COPY_PATH: i32 = 116;
pub(super) const FOLDERS: i32 = 118;
pub(super) const UP: i32 = 119;
pub(super) const DRIVES: i32 = 120;
pub(super) const MINIMIZE: i32 = 122;
pub(super) const CLOSE: i32 = 123;
pub(super) const IDS: [i32; 16] = [
    DIR, BROWSE, DESKTOP, REPAIR, HID, USB, NOTICE, TARGET, COPY_PATH, DRIVES, UP, FOLDERS,
    BACK, ACTION, MINIMIZE, CLOSE,
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Field,
    Normal,
    Primary,
    Danger,
    Chrome,
    Switch(bool),
    Folders,
}
#[derive(Clone, Copy)]
pub(super) struct Widget {
    pub id: i32,
    pub rect: [i32; 4],
    pub title: &'static str,
    pub role: Role,
    pub enabled: bool,
}
impl Widget {
    fn new(id: i32, rect: [i32; 4], title: &'static str, role: Role) -> Self {
        Self {
            id,
            rect,
            title,
            role,
            enabled: true,
        }
    }
    fn enabled(mut self, v: bool) -> Self {
        self.enabled = v;
        self
    }
}

impl View {
    pub fn fields(&self) -> Vec<Widget> {
        use Role::*;
        let mut out = Vec::with_capacity(10);
        let back = |name| Widget::new(BACK, [374, 375, 106, 34], name, Normal);
        let action = |name| Widget::new(ACTION, [490, 375, 144, 34], name, Primary);
        let field = |id, y| Widget::new(id, [42, y, 456, 22], "", Field);
        match &self.page {
            Page::Ready => {
                out.push(field(DIR, 173));
                out.push(Widget::new(BROWSE, [522, 165, 112, 38], "浏览", Normal));
                out.push(Widget::new(
                    DESKTOP,
                    [30, 218, 604, 52],
                    "创建桌面快捷方式",
                    Switch(self.plan.desktop),
                ));
                out.push(Widget::new(REPAIR, [522, 290, 100, 32], "驱动设置", Normal));
                out.push(back("取消"));
                out.push(action("开始安装"));
            }
            Page::Drivers => {
                out.push(Widget::new(
                    HID,
                    [30, 151, 604, 65],
                    "重新安装 HidHide",
                    Switch(self.repair.hidhide),
                ));
                out.push(Widget::new(
                    USB,
                    [30, 227, 604, 65],
                    "重新安装 USB/IP",
                    Switch(self.repair.usbip),
                ));
                out.push(back("取消"));
                out.push(action("保存设置"));
            }
            Page::Browse => {
                out.push(Widget::new(DRIVES, [30, 99, 90, 32], "此电脑", Normal).enabled(!self.loading));
                out.push(
                    Widget::new(UP, [128, 99, 90, 32], "上一级", Normal)
                        .enabled(self.has_parent && !self.loading),
                );
                out.push(Widget::new(FOLDERS, [32, 145, 600, 174], "", Folders).enabled(!self.loading));
                out.push(back("返回"));
                out.push(action("选择此目录").enabled(self.can_choose));
            }
            Page::Installing => {
                if self.step.cancellable() {
                    out.push(
                        Widget::new(
                            BACK,
                            [502, 375, 132, 34],
                            if self.cancelling {
                                "正在取消"
                            } else {
                                "取消等待"
                            },
                            Normal,
                        )
                        .enabled(!self.cancelling),
                    );
                }
            }
            Page::Ask(question) => {
                out.push(Widget::new(NOTICE, [47, 171, 570, 132], "", Field));
                out.push(back("取消安装"));
                let mut ok = action(question.action());
                if matches!(question, Question::Legacy(_)) {
                    ok.role = Danger;
                }
                out.push(ok);
            }
            Page::Failed => {
                out.push(Widget::new(NOTICE, [47, 164, 570, 150], "", Field));
                out.push(back("返回设置"));
                out.push(action("重试安装"));
            }
            Page::Done(_) => {
                let shift = if self.wrapped { 20 } else { 0 };
                out.push(Widget::new(TARGET, [42, 174, 456, 22 + shift], "", Field));
                out.push(Widget::new(
                    COPY_PATH,
                    [522, 166 + shift / 2, 112, 38],
                    "复制路径",
                    Normal,
                ));
                out.push(action("完成"));
            }
        }
        out.push(Widget::new(MINIMIZE, [582, 1, 40, 42], "最小化", Chrome));
        let close_enabled =
            !matches!(self.page, Page::Installing) || self.step.cancellable() && !self.cancelling;
        out.push(Widget::new(CLOSE, [622, 1, 41, 42], "关闭", Chrome).enabled(close_enabled));
        out
    }

    pub fn draw(&self, c: &Canvas, focused: i32) {
        c.fill(0, 0, WIDTH, HEIGHT, EDGE);
        c.fill(1, 1, WIDTH - 2, HEIGHT - 2, BG);
        c.fill(1, 1, WIDTH - 2, BAR_H - 1, BAR);
        c.fill(1, BAR_H, WIDTH - 2, 1, EDGE);
        c.emblem();
        c.text(50, 0, 106, BAR_H, "SISR Studio", 15, WHITE, true, 0);
        c.fill(159, 14, 1, 16, 0x353d49);
        c.label(173, 0, 180, BAR_H, "安装程序", DIM);
        c.fill(1, FOOT, WIDTH - 2, 1, EDGE);
        c.fill(1, FOOT + 1, WIDTH - 2, HEIGHT - FOOT - 2, BAR);
        let foot = |s: &str, tint| c.label(30, FOOT + 1, 338, HEIGHT - FOOT - 2, s, tint);
        let title = |s: &str| c.text(30, 63, 500, 36, s, 23, WHITE, true, 0);
        let intro = |s: &str| c.label(31, 101, 590, 25, s, DIM);
        let border = |id| if focused == id { BLUE } else { 0x39414e };
        match &self.page {
            Page::Ready => {
                title("安装设置");
                intro("选择安装位置。升级时会保留你的布局和应用设置。");
                c.smooth(514, 62, 108, 68, BG, |icon| icon.controller(1, 1));
                c.text(30, 135, 390, 24, "安装目录", 13, INK, true, 0);
                c.panel(30, 165, 480, 38, INPUT, border(DIR));
                c.panel(30, 280, 604, 52, SURF, EDGE);
                c.text(46, 280, 98, 52, "手柄驱动", 14, INK, true, 0);
                c.label(
                    144,
                    280,
                    365,
                    52,
                    self.plan.drivers.note(),
                    if self.plan.drivers == Drivers::default() {
                        DIM
                    } else {
                        AMBER
                    },
                );
                if self.feedback.is_empty() {
                    foot(
                        &format!("{}   ·   Windows x64", version().replace("-beta", " Beta")),
                        DIM,
                    );
                } else {
                    foot(&self.feedback, if self.error { RED } else { CYAN });
                }
            }
            Page::Drivers => {
                title("手柄驱动");
                intro("缺少的驱动会自动安装。现有驱动工作正常时，无需开启重装。");
                c.label(
                    31,
                    304,
                    596,
                    30,
                    "HidHide 会优先原位修复。重装 USB/IP 会先卸载原驱动。",
                    AMBER,
                );
                foot("设置仅用于本次安装", DIM);
            }
            Page::Browse => {
                c.text(30, 55, 530, 34, "选择安装目录", 20, WHITE, true, 0);
                c.text(231, 99, 403, 32, &self.location, 13, INK, false, 0x4000);
                c.panel(30, 143, 604, 178, INPUT, border(FOLDERS));
                c.label(
                    31,
                    324,
                    606,
                    29,
                    &self.feedback,
                    if self.error { RED } else { DIM },
                );
                if self.destination.is_empty() {
                    foot("选择磁盘或文件夹", DIM);
                } else {
                    c.text(
                        30,
                        FOOT + 1,
                        333,
                        HEIGHT - FOOT - 2,
                        &self.destination,
                        13,
                        CYAN,
                        false,
                        0x4000,
                    );
                }
            }
            Page::Installing => {
                let (now, pct, current) = self.step.details();
                title(if self.cancelling {
                    "正在取消安装"
                } else {
                    "正在安装"
                });
                c.text(480, 62, 154, 40, &format!("{pct}%"), 22, CYAN, true, 2);
                c.rounded(30, 115, 604, 8, 4, 0x2b3441);
                c.gradient(30, 115, 604 * pct as i32 / 100, 8, 0x25afff, 0x1888dc);
                c.panel(30, 145, 604, 189, SURF, EDGE);
                for (i, s) in flow::STEPS.iter().enumerate() {
                    let y = 169 + i as i32 * 35;
                    c.smooth(46, y - 10, 20, 20, SURF, |marker| {
                        if i < now {
                            marker.tick(10, 10, GREEN);
                        } else if i == now {
                            marker.dot(10, 10, 7, 0x204666);
                            marker.dot(10, 10, 4, BLUE);
                        } else {
                            marker.dot(10, 10, 3, 0x536171);
                        }
                    });
                    let text = if i != now {
                        *s
                    } else if self.cancelling {
                        "正在清理临时文件"
                    } else {
                        current
                    };
                    c.text(
                        79,
                        y - 15,
                        530,
                        30,
                        text,
                        14,
                        if i < now {
                            INK
                        } else if i == now {
                            CYAN
                        } else {
                            MUTED
                        },
                        i == now,
                        0,
                    );
                }
                if self.step.cancellable() {
                    let note = if self.step == Step::Helpers {
                        "请等待手柄组件安全退出。"
                    } else {
                        "如有保存提示，请在 Studio 中确认。"
                    };
                    c.label(30, FOOT + 1, 457, HEIGHT - FOOT - 2, note, DIM);
                } else {
                    c.text(
                        30,
                        FOOT + 1,
                        604,
                        HEIGHT - FOOT - 2,
                        &self.plan.dir.to_string_lossy(),
                        13,
                        DIM,
                        false,
                        0x4000,
                    );
                }
            }
            Page::Ask(q) => {
                title(q.title());
                intro(if matches!(q, Question::Legacy(_)) {
                    "请确认是否结束这个进程。"
                } else {
                    "需要先退出正在使用此安装目录的 Studio。"
                });
                c.panel(30, 150, 604, 175, SURF, EDGE);
                foot("安装已暂停", AMBER);
            }
            Page::Failed => {
                title("安装未完成");
                intro("请检查下方信息。可以返回修改安装位置或驱动设置。");
                c.panel(30, 145, 604, 188, SURF, EDGE);
                foot("安装已停止", RED);
            }
            Page::Done(result) => {
                let shift = if self.wrapped { 20 } else { 0 };
                c.smooth(29, 66, 30, 30, BG, |icon| {
                    icon.dot(15, 15, 14, 0x253b2b);
                    icon.tick(15, 15, GREEN);
                });
                c.text(70, 63, 490, 36, "安装完成", 23, WHITE, true, 0);
                intro("在 Steam 选择「添加游戏 → 添加非 Steam 游戏 → 浏览」，粘贴下方路径。");
                c.text(30, 136, 380, 24, "程序路径", 13, INK, true, 0);
                c.panel(30, 166, 480, 38 + shift, INPUT, border(TARGET));
                c.label(
                    31,
                    216 + shift,
                    601,
                    26,
                    "添加后，在游戏属性的「控制器」中启用 Steam Input。",
                    DIM,
                );
                let note = result.note();
                if !note.is_empty() {
                    c.text(31, 245 + shift, 603, 26, &note, 12, AMBER, false, 0);
                }
                if self.feedback.is_empty() {
                    c.label(
                        30,
                        FOOT + 1,
                        440,
                        HEIGHT - FOOT - 2,
                        "已有相同的 Steam 库入口时，无需重复添加。",
                        DIM,
                    );
                } else {
                    c.label(
                        30,
                        FOOT + 1,
                        440,
                        HEIGHT - FOOT - 2,
                        &self.feedback,
                        if self.error { AMBER } else { CYAN },
                    );
                }
            }
        }
    }
}

impl Widget {
    pub fn draw(&self, c: &Canvas, hot: bool, focus: bool, pressed: bool) {
        let [_, _, w, h] = self.rect;
        let bg = match self.role {
            Role::Chrome => BAR,
            _ if matches!(self.id, BACK | ACTION) => BAR,
            _ if self.id == REPAIR => SURF,
            _ => BG,
        };
        let down = pressed && self.enabled;
        let over = hot && self.enabled;
        c.fill(0, 0, w + 1, h + 1, bg);
        let tint = if !self.enabled {
            MUTED
        } else if over || down {
            WHITE
        } else {
            INK
        };
        let y = h / 2;
        match self.role {
            Role::Chrome => {
                let x = w / 2;
                if over {
                    c.fill(0, 0, w, h, if self.id == CLOSE { 0xc7404c } else { KEY });
                }
                let col = if over {
                    WHITE
                } else if self.enabled {
                    DIM
                } else {
                    KEY
                };
                if self.id == CLOSE {
                    c.line(&[(x - 5, y - 5), (x + 6, y + 6)], 1, col);
                    c.line(&[(x - 5, y + 5), (x + 6, y - 6)], 1, col);
                } else {
                    c.fill(x - 5, y, 11, 1, col);
                }
            }
            Role::Switch(on) => {
                c.panel(
                    0,
                    0,
                    w,
                    h,
                    if over { ROW } else { SURF },
                    if focus { CYAN } else { EDGE },
                );
                let note = match self.id {
                    HID => "隐藏实体手柄，防止重复输入",
                    USB => "提供虚拟手柄输出",
                    _ => "",
                };
                if note.is_empty() {
                    c.text(16, 0, w - 98, h, self.title, 14, INK, true, 0);
                } else {
                    c.text(16, 7, w - 98, 25, self.title, 14, INK, true, 0);
                    c.label(16, 31, w - 98, 25, note, DIM);
                }
                c.smooth(w - 57, y - 11, 42, 22, if over { ROW } else { SURF }, |s| {
                    s.rounded(
                        1,
                        1,
                        40,
                        20,
                        10,
                        if on {
                            if down { 0x137cc3 } else { BLUE }
                        } else if over {
                            0x586373
                        } else {
                            KEY
                        },
                    );
                    s.dot(if on { 31 } else { 11 }, 11, 8, if on { WHITE } else { 0xd7dfe7 });
                });
            }
            Role::Normal | Role::Primary | Role::Danger => {
                if !self.enabled {
                    c.rounded(0, 0, w, h, 3, ROW);
                } else if self.role == Role::Primary {
                    let (a, b) = if down {
                        (0x1485dc, 0x166aa2)
                    } else if over {
                        (0x46baff, 0x209cff)
                    } else {
                        (0x22a7ff, 0x1785d4)
                    };
                    c.gradient(0, 0, w, h, a, b);
                } else if self.role == Role::Danger {
                    c.rounded(0, 0, w, h, 3, if over { 0xcc4d57 } else { 0xa23742 });
                } else {
                    c.rounded(
                        0,
                        0,
                        w,
                        h,
                        3,
                        if down {
                            0x293647
                        } else if over {
                            0x536276
                        } else {
                            KEY
                        },
                    );
                }
                let mut offset = 0;
                if matches!(self.id, COPY_PATH) {
                    offset = 18;
                    c.line(
                        &[(22, y - 4), (19, y - 4), (19, y + 7), (28, y + 7), (28, y + 5)],
                        1,
                        tint,
                    );
                    c.line(
                        &[(22, y - 7), (31, y - 7), (31, y + 3), (22, y + 3), (22, y - 7)],
                        1,
                        tint,
                    );
                }
                let strong = self.role != Role::Normal;
                c.text(
                    offset,
                    i32::from(down),
                    w - offset,
                    h,
                    self.title,
                    14,
                    if strong && self.enabled { WHITE } else { tint },
                    strong,
                    1,
                );
            }
            _ => return,
        }
        if focus && self.enabled && !matches!(self.role, Role::Switch(_)) {
            c.line(
                &[(2, 2), (w - 3, 2), (w - 3, h - 3), (2, h - 3), (2, 2)],
                1,
                if self.role == Role::Primary {
                    0x7ad1ff
                } else {
                    CYAN
                },
            );
        }
    }
}
