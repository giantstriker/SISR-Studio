use super::*;
use draw::{buffered, px, rect};
const WM_DESTROY: u32 = 2;
const WM_COMMAND: u32 = 0x111;
const WM_KEYDOWN: u32 = 0x100;
const WM_PAINT: u32 = 0xf;
const WM_DRAWITEM: u32 = 0x2b;
const WM_PRINTCLIENT: u32 = 0x318;
const WM_DPICHANGED: u32 = 0x02e0;
const WM_NCHITTEST: u32 = 0x84;
const WM_NCDESTROY: u32 = 0x82;
const WM_ERASEBKGND: u32 = 0x14;
const WM_SETFONT: u32 = 0x30;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_MOUSELEAVE: u32 = 0x2a3;
const WM_SETCURSOR: u32 = 0x20;
const WM_CTLCOLOREDIT: u32 = 0x133;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const WM_CTLCOLORLISTBOX: u32 = 0x134;
const SW_SHOWNA: i32 = 8;
const SW_HIDE: i32 = 0;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const ES_READONLY: u32 = 0x800;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_MULTILINE: u32 = 4;
const BS_OWNERDRAW: u32 = 0x0b;
const LBS_NOTIFY: u32 = 1;
const LBS_NOINTEGRALHEIGHT: u32 = 0x100;

unsafe extern "system" fn button(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let changed = alter(|u| {
                let last = u.hot;
                u.hot = h;
                last != h
            });
            if changed {
                let mut track = Track {
                    size: std::mem::size_of::<Track>() as u32,
                    flags: 2,
                    hwnd: h,
                    time: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut track);
                }
                invalidate(h);
            }
        }
        WM_MOUSELEAVE => {
            alter(|u| {
                if u.hot == h {
                    u.hot = null_mut();
                }
            });
            invalidate(h);
        }
        WM_SETCURSOR => {
            unsafe {
                SetCursor(LoadCursorW(null_mut(), 32649 as *const u16));
            }
            return 1;
        }
        _ => (),
    }
    unsafe { DefSubclassProc(h, msg, w, l) }
}

fn make_fields(h: HWND) -> bool {
    let instance = unsafe { GetModuleHandleW(null()) };
    for id in IDS {
        let (class, style) = match id {
            DIR => ("EDIT", ES_AUTOHSCROLL),
            TARGET => ("EDIT", ES_MULTILINE | ES_READONLY | 0x40),
            NOTICE => ("EDIT", ES_MULTILINE | ES_READONLY | WS_VSCROLL),
            FOLDERS => ("LISTBOX", WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT),
            _ => ("BUTTON", BS_OWNERDRAW),
        };
        let ctrl = unsafe {
            CreateWindowExW(
                0,
                wide(class).as_ptr(),
                null(),
                WS_CHILD | WS_TABSTOP | style,
                0,
                0,
                1,
                1,
                h,
                id as HMENU,
                instance,
                null_mut(),
            )
        };
        if ctrl.is_null() {
            return false;
        }
        if class == "BUTTON" {
            unsafe {
                SetWindowSubclass(ctrl, button, id as usize, 0);
            }
        }
    }
    // Keep one more unit than the accepted limit: never silently truncate
    // a long pasted path and then install to a different location.
    unsafe {
        SendMessageW(item(h, DIR), 0xc5, flow::PATH_LIMIT + 1, 0);
    }
    set_text(item(h, DIR), &view().plan.dir.to_string_lossy());
    update_font(h);
    true
}

fn update_font(h: HWND) {
    let font = draw::font(14, false, view().dpi);
    if font.is_null() {
        return;
    }
    for id in [DIR, TARGET, NOTICE, FOLDERS] {
        unsafe {
            SendMessageW(item(h, id), WM_SETFONT, font as usize, 0);
        }
    }
    let prev = alter(|u| std::mem::replace(&mut u.field_font, font));
    if !prev.is_null() {
        unsafe {
            DeleteObject(prev);
        }
    }
}

pub(super) fn layout(h: HWND, focus: i32) {
    let mut v = view();
    if matches!(v.page, Page::Done(_)) {
        let r = rect(42, 174, 456, 22, v.dpi);
        let target = item(h, TARGET);
        let lines = unsafe {
            MoveWindow(target, r.left, r.top, r.right - r.left, r.bottom - r.top, 0);
            SendMessageW(target, 0xba, 0, 0)
        };
        v.wrapped = lines > 1;
        alter(|u| u.view.wrapped = v.wrapped);
    }
    let widgets = v.fields();
    alter(|u| u.hot = null_mut());
    for id in IDS {
        let ctrl = item(h, id);
        let Some(widget) = widgets.iter().find(|x| x.id == id) else {
            unsafe {
                ShowWindow(ctrl, SW_HIDE);
            }
            continue;
        };
        let [x, y, w, height] = widget.rect;
        let r = rect(x, y, w, height, v.dpi);
        if !widget.title.is_empty() {
            set_text(ctrl, widget.title);
        }
        unsafe {
            MoveWindow(ctrl, r.left, r.top, r.right - r.left, r.bottom - r.top, 0);
            EnableWindow(ctrl, i32::from(widget.enabled));
            ShowWindow(ctrl, SW_SHOWNA);
            if id == NOTICE {
                let lines = SendMessageW(ctrl, 0xba, 0, 0);
                ShowScrollBar(ctrl, 1, i32::from(lines > 5));
            }
            if id == TARGET && v.wrapped {
                // For paths longer than two lines, make the file name visible.
                let lines = SendMessageW(ctrl, 0xba, 0, 0);
                SendMessageW(ctrl, 0xb6, 0, lines - 2 - SendMessageW(ctrl, 0xce, 0, 0));
            }
        }
        invalidate(ctrl);
    }
    if focus >= 0 {
        let target = if widgets.iter().any(|b| b.id == focus && b.enabled) {
            item(h, focus)
        } else {
            h
        };
        unsafe {
            SetFocus(target);
        }
    }
    invalidate(h);
}

fn paint(h: HWND, dc: HDC) {
    let v = view();
    let mut rect = RECT::default();
    let focused = unsafe { GetDlgCtrlID(GetFocus()) };
    unsafe {
        GetClientRect(h, &mut rect);
    }
    buffered(dc, rect.right, rect.bottom, v.dpi, |c| v.draw(c, focused));
}

fn tab(h: HWND, current: i32, prev: bool) {
    let mut active = view()
        .fields()
        .into_iter()
        .filter(|x| x.enabled)
        .map(|x| x.id)
        .collect::<Vec<_>>();
    if prev {
        active.reverse();
    }
    if active.is_empty() {
        return;
    }
    let next = active
        .iter()
        .position(|&v| v == current)
        .map_or(0, |i| (i + 1) % active.len());
    unsafe {
        SetFocus(item(h, active[next]));
    }
    invalidate(h);
}

fn key(h: HWND, k: usize, repeat: bool) -> bool {
    let field = unsafe { GetFocus() };
    let id = unsafe { GetDlgCtrlID(field) };
    match k {
        9 => tab(h, id, unsafe { GetKeyState(0x10) < 0 }),
        27 => {
            if !repeat {
                match view().page {
                    Page::Done(_) | Page::Ready => close(h),
                    _ => click(h, BACK),
                }
            }
        }
        13 => {
            if !repeat {
                match id {
                    FOLDERS => folders::open(h),
                    NOTICE => (),
                    DIR | TARGET => click(h, ACTION),
                    0 if matches!(view().page, Page::Ready | Page::Done(_)) => click(h, ACTION),
                    _ => click(h, id),
                }
            }
        }
        0x41 if matches!(id, DIR | NOTICE | TARGET) && unsafe { GetKeyState(0x11) < 0 } => unsafe {
            SendMessageW(field, 0xb1, 0, -1);
        },
        _ => return false,
    }
    true
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        1 => {
            if make_fields(h) {
                layout(h, -1);
                0
            } else {
                -1
            }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            unsafe {
                let mut ps = std::mem::zeroed::<Paint>();
                let dc = BeginPaint(h, &mut ps);
                paint(h, dc);
                EndPaint(h, &ps);
            }
            0
        }
        WM_PRINTCLIENT => {
            paint(h, w as HDC);
            0
        }
        WM_DRAWITEM if l != 0 => {
            let draw = unsafe { &*(l as *const Draw) };
            if draw.kind != 4 {
                return 0;
            }
            let v = view();
            if let Some(widget) = v.fields().into_iter().find(|b| b.id == draw.id as i32) {
                let hot = alter(|u| u.hot == draw.window);
                buffered(draw.dc, draw.rect.right, draw.rect.bottom, v.dpi, |c| {
                    widget.draw(
                        c,
                        hot,
                        draw.state & 0x10 != 0 && draw.state & 0x200 == 0,
                        draw.state & 1 != 0,
                    );
                });
            }
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            let bg = if unsafe { GetDlgCtrlID(l as HWND) } == NOTICE {
                draw::SURF
            } else {
                draw::INPUT
            };
            unsafe {
                SetBkColor(dc, draw::rgb(bg));
                SetTextColor(dc, draw::rgb(draw::INK));
            }
            draw::brush(dc, bg) as isize
        }
        WM_NCHITTEST => {
            let mut at = Point {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            unsafe {
                ScreenToClient(h, &mut at);
            }
            let dpi = alter(|u| u.view.dpi);
            if at.y < px(BAR_H, dpi) && at.x < px(582, dpi) {
                2
            } else {
                1
            }
        }
        WM_DPICHANGED if l != 0 => {
            let proposed = unsafe { *(l as *const RECT) };
            let (r, dpi) = placement(w as u16 as i32, Some(proposed));
            alter(|u| u.view.dpi = dpi);
            unsafe {
                MoveWindow(h, r.left, r.top, r.right - r.left, r.bottom - r.top, 0);
            }
            update_font(h);
            layout(h, -1);
            0
        }
        WM_COMMAND => {
            let id = (w & 0xffff) as i32;
            let notification = ((w >> 16) & 0xffff) as u32;
            if id == FOLDERS && matches!(view().page, Page::Browse) {
                match notification {
                    folders::SELECT => folders::select(h),
                    folders::OPEN => folders::open(h),
                    _ => (),
                }
            } else if matches!(id, DIR | TARGET | NOTICE) {
                if id == DIR && notification == 0x300 {
                    alter(|u| {
                        u.view.feedback.clear();
                        u.view.error = false;
                    });
                    invalidate(h);
                } else if matches!(notification, 0x100 | 0x200) {
                    invalidate(h);
                }
            } else if notification == 0 {
                click(h, id);
            }
            0
        }
        flow::WAKE => {
            update(h);
            0
        }
        folders::LOADED => {
            folders::loaded(h);
            0
        }
        WM_CLOSE => {
            close(h);
            0
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCDESTROY => {
            alter(|u| *u = Window::new(View::new(Plan::new(PathBuf::new()), 96)));
            unsafe { DefWindowProcW(h, msg, w, l) }
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

fn placement(dpi: i32, requested: Option<RECT>) -> (RECT, i32) {
    let point = requested.map_or(Point::default(), |r| Point {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    });
    let mut info = Monitor {
        size: std::mem::size_of::<Monitor>() as u32,
        bounds: RECT::default(),
        work: RECT::default(),
        flags: 0,
    };
    if unsafe { GetMonitorInfoW(MonitorFromPoint(point, 2), &mut info) } == 0 {
        info.work = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
    }
    fit(info.work, dpi, requested)
}

pub(super) fn fit(area: RECT, dpi: i32, requested: Option<RECT>) -> (RECT, i32) {
    let w = (area.right - area.left).max(1);
    let h = (area.bottom - area.top).max(1);
    let dpi = dpi.min((w - 16) * 96 / WIDTH).min((h - 16) * 96 / HEIGHT).max(48);
    let (ww, hh) = (px(WIDTH, dpi), px(HEIGHT, dpi));
    let x = requested
        .map_or(area.left + (w - ww) / 2, |r| r.left)
        .clamp(area.left, (area.right - ww).max(area.left));
    let y = requested
        .map_or(area.top + (h - hh) / 2, |r| r.top)
        .clamp(area.top, (area.bottom - hh).max(area.top));
    (
        RECT {
            left: x,
            top: y,
            right: x + ww,
            bottom: y + hh,
        },
        dpi,
    )
}

pub(super) fn create(plan: Plan, dpi: i32) -> HWND {
    let (r, dpi) = placement(dpi, None);
    alter(|u| *u = Window::new(View::new(plan, dpi)));
    let class = wide("SISRStudioSetupWnd");
    unsafe {
        let inst = GetModuleHandleW(null());
        let icon = |n| LoadImageW(inst, 1 as *const u16, 1, n, n, 0x8000);
        let wc = WNDCLASSEXW {
            cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: inst,
            h_icon: icon(32),
            h_icon_sm: icon(16),
            h_cursor: LoadCursorW(null_mut(), 32512 as *const u16),
            hbr_background: null_mut(),
            lpsz_menu_name: null(),
            lpsz_class_name: class.as_ptr(),
        };
        RegisterClassExW(&wc);
        let style = 0x8000_0000 | 0x0008_0000 | 0x0002_0000 | WS_CLIPCHILDREN;
        CreateWindowExW(
            0x40000,
            class.as_ptr(),
            wide(&format!("SISR Studio {}", setup_label())).as_ptr(),
            style,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            null_mut(),
            null_mut(),
            inst,
            null_mut(),
        )
    }
}

pub(super) fn run(plan: Plan) {
    unsafe {
        SetErrorMode(0x0001 | 0x8000);
        let hwnd = create(plan, GetDpiForSystem() as i32);
        if hwnd.is_null() {
            return;
        }
        ShowWindow(hwnd, 1);
        SetFocus(item(hwnd, ACTION));
        UpdateWindow(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && key(hwnd, msg.w_param, msg.l_param & (1 << 30) != 0) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
