//! Observe synthetic output only while the live layout page is active.
//! Injected Windows input is not proof of which program produced it.
//! No text, codes or device paths are persisted.
use super::{
    AtomicBool, AtomicIsize, Duration, Instant, KbmEvent, MouseButton, Mutex, Ordering, VecDeque,
    WheelDir, c_void,
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HHOOK,
        KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostMessageW, RegisterClassW, SetWindowsHookExW,
        TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_INPUT,
        WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
        WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
        WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW,
    },
};

const LLKHF_INJECTED: u32 = 0x0000_0010;
const LLKHF_LOWER_IL_INJECTED: u32 = 0x0000_0002;
const LLMHF_INJECTED: u32 = 0x0000_0001;
const LLMHF_LOWER_IL_INJECTED: u32 = 0x0000_0002;
const WM_SYNC_HOOKS: u32 = WM_APP + 1;

const RIDEV_INPUTSINK: u32 = 0x0000_0100;
const RID_INPUT: u32 = 0x1000_0003;
const RIDI_DEVICENAME: u32 = 0x2000_0007;
const RIM_TYPEMOUSE: u32 = 0;
const RIM_TYPEKEYBOARD: u32 = 1;
const MOUSE_MOVE_ABSOLUTE: u16 = 0x0001;
const RI_KEY_BREAK: u16 = 0x0001;

#[repr(C)]
pub(super) struct RawInputDevice {
    pub us_usage_page: u16,
    pub us_usage: u16,
    pub dw_flags: u32,
    pub hwnd_target: *mut c_void,
}

#[repr(C)]
pub(super) struct RawInputHeader {
    pub dw_type: u32,
    pub dw_size: u32,
    pub h_device: *mut c_void,
    pub w_param: usize,
}

#[repr(C)]
pub(super) struct RawMouse {
    pub us_flags: u16,
    pub _pad: u16,
    pub us_button_flags: u16,
    pub us_button_data: u16,
    pub ul_raw_buttons: u32,
    pub l_last_x: i32,
    pub l_last_y: i32,
    pub ul_extra_information: u32,
}

#[repr(C)]
pub(super) struct RawKeyboard {
    pub make_code: u16,
    pub flags: u16,
    pub reserved: u16,
    pub vkey: u16,
    pub message: u32,
    pub extra_information: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterRawInputDevices(
        devices: *const RawInputDevice,
        num_devices: u32,
        cb_size: u32,
    ) -> i32;
    fn GetRawInputData(
        h_raw_input: *mut c_void,
        ui_command: u32,
        p_data: *mut c_void,
        pcb_size: *mut u32,
        cb_size_header: u32,
    ) -> u32;
    fn GetRawInputDeviceInfoW(handle: usize, command: u32, data: *mut u32, size: *mut u32) -> u32;
}

const HEARTBEAT: Duration = Duration::from_secs(2);
const RIDEV_DEVNOTIFY: u32 = 0x2000;
const WM_INPUT_DEVICE_CHANGE: u32 = 0x00fe;
const QUEUE_LIMIT: usize = 192;

#[derive(Default)]
pub(super) struct Drain {
    pub dx: i32,
    pub dy: i32,
    pub moved: bool,
    pub reset: bool,
    pub origins: u8,
}

struct Buffer {
    events: VecDeque<KbmEvent>,
    motion: Drain,
    last_abs: [Option<(Instant, i32, i32)>; 15],
    devices: [usize; 15],
    last_ll_pt: Option<(Instant, i32, i32)>,
    keys: [u16; 270],
    buttons: [u16; 5],
}

impl Buffer {
    const fn new() -> Self {
        Self {
            events: VecDeque::new(),
            motion: Drain {
                dx: 0,
                dy: 0,
                moved: false,
                reset: false,
                origins: 0,
            },
            last_abs: [None; 15],
            devices: [0; 15],
            last_ll_pt: None,
            keys: [0; 270],
            buttons: [0; 5],
        }
    }

    // Bit zero is the Windows injected stream. Each verified USB handle
    // has a separate slot, independent of the short-lived discovery cache.
    fn usb_bit(&mut self, handle: usize) -> Option<u16> {
        if handle == 0 {
            return None;
        }
        let index = self
            .devices
            .iter()
            .position(|&h| h == handle)
            .or_else(|| self.devices.iter().position(|&h| h == 0))
            .or_else(|| {
                let used = self.held_mask();
                (0..self.devices.len()).find(|i| used & (2u16 << i) == 0)
            })?;
        if self.devices[index] != handle {
            self.devices[index] = handle;
            self.last_abs[index] = None;
        }
        Some(2u16 << index)
    }

    fn held_mask(&self) -> u16 {
        self.keys
            .iter()
            .chain(self.buttons.iter())
            .fold(0, |all, &v| all | v)
    }

    fn remove_device(&mut self, handle: usize) {
        if handle == 0 {
            return;
        }
        let Some(i) = self.devices.iter().position(|&h| h == handle) else {
            return;
        };
        self.devices[i] = 0;
        self.last_abs[i] = None;
        let bit = 2u16 << i;
        for vk in 0..self.keys.len() {
            if self.keys[vk] & bit != 0 {
                self.record(
                    KbmEvent::Key {
                        vk: vk as u16,
                        down: false,
                    },
                    bit,
                );
            }
        }
        for button in [
            MouseButton::Left,
            MouseButton::Right,
            MouseButton::Middle,
            MouseButton::Side1,
            MouseButton::Side2,
        ] {
            if self.buttons[button as usize] & bit != 0 {
                self.record(
                    KbmEvent::MouseBtn {
                        button,
                        down: false,
                    },
                    bit,
                );
            }
        }
    }

    fn push_event(&mut self, ev: KbmEvent) {
        self.observe(ev, 1)
    }

    fn observe(&mut self, ev: KbmEvent, bit: u16) {
        // Match nonspecific releases before deduplication, but only inside
        // the originating stream. Other devices can still hold either side.
        if let KbmEvent::Key { vk, down: false } = ev {
            let other = match vk {
                0x10..=0x12 => {
                    let left = 0xa0 + (vk - 0x10) * 2;
                    [left, left + 1]
                }
                0xa0..=0xa5 => [0x10 + (vk - 0xa0) / 2, 0],
                _ => [0, 0],
            };
            for key in other {
                if key != 0 && self.keys[key as usize] & bit != 0 {
                    self.record(
                        KbmEvent::Key {
                            vk: key,
                            down: false,
                        },
                        bit,
                    );
                }
            }
        }
        self.record(ev, bit);
    }

    fn record(&mut self, ev: KbmEvent, bit: u16) {
        // Filter unassigned and IME packet codes before changing the active
        // source or retaining a key that the visible history won't accept.
        if let KbmEvent::Key { vk, .. } = ev
            && (matches!(vk, 0 | 0xe7 | 0xff) || (vk > 0xff && vk != 0x10d))
        {
            return;
        }
        let change = match ev {
            KbmEvent::Key { vk, down } => self.keys.get_mut(usize::from(vk)).map(|s| (s, down)),
            KbmEvent::MouseBtn { button, down } => Some((&mut self.buttons[button as usize], down)),
            _ => None,
        };
        if let Some((state, down)) = change {
            if (*state & bit != 0) == down {
                return;
            }
            // Even a short tap hidden behind another device's held key is
            // relevant to the origin label, but need not duplicate a chip.
            self.motion.origins |= if bit == 1 { 1 } else { 2 };
            let held = *state != 0;
            if down {
                *state |= bit
            } else {
                *state &= !bit
            }
            // Auto-repeat cannot evict a release. A key held by both live
            // sources is released only after the last source lets go.
            if held == (*state != 0) {
                return;
            }
        } else {
            self.motion.origins |= if bit == 1 { 1 } else { 2 };
        }
        if self.events.len() >= QUEUE_LIMIT {
            self.events.pop_front();
            self.motion.reset = true;
        }
        self.events.push_back(ev);
    }
    fn add_delta(&mut self, dx: i32, dy: i32) {
        self.motion.dx = self.motion.dx.saturating_add(dx);
        self.motion.dy = self.motion.dy.saturating_add(dy);
        self.motion.moved = true;
    }
    fn invalidate(&mut self) {
        self.events.clear();
        self.keys.fill(0);
        self.buttons.fill(0);
        self.motion = Drain {
            reset: true,
            ..Default::default()
        };
        self.last_abs.fill(None);
        self.devices.fill(0);
        self.last_ll_pt = None;
    }
    fn take(&mut self, out: &mut Vec<KbmEvent>) -> Drain {
        let mut motion = std::mem::take(&mut self.motion);
        let held = self.held_mask();
        motion.origins |= (held & 1) as u8 | (u8::from(held & !1 != 0) << 1);
        out.extend(self.events.drain(..));
        if motion.reset {
            // Reconcile even a button pressed before the oldest queued event.
            for (i, s) in self.keys.iter().enumerate() {
                if *s != 0 {
                    out.push(KbmEvent::Key {
                        vk: i as u16,
                        down: true,
                    });
                }
            }
            for button in [
                MouseButton::Left,
                MouseButton::Right,
                MouseButton::Middle,
                MouseButton::Side1,
                MouseButton::Side2,
            ] {
                if self.buttons[button as usize] != 0 {
                    out.push(KbmEvent::MouseBtn { button, down: true });
                }
            }
        }
        motion
    }
}

static CAPTURING: AtomicBool = AtomicBool::new(false);
static HWND_ADDR: AtomicIsize = AtomicIsize::new(0);
static WORKER: AtomicBool = AtomicBool::new(false);
static READY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static BUF: Mutex<Buffer> = Mutex::new(Buffer::new());

fn key_code(vk: u16, scan: u16, extended: bool) -> u16 {
    match vk {
        0x0d if extended => 0x10d,
        0x10 if scan == 0x2a => 0xa0,
        0x10 if scan == 0x36 => 0xa1,
        0x11 if extended => 0xa3,
        0x11 if scan != 0 => 0xa2,
        0x12 if extended => 0xa5,
        0x12 if scan != 0 => 0xa4,
        _ => vk,
    }
}

thread_local! {
    static DEVICES:std::cell::RefCell<Vec<(usize,u32,Instant,bool)>>=const{std::cell::RefCell::new(Vec::new())};
}

fn expected_usb_product(kind: u32, product: Option<(u16, u16)>) -> bool {
    matches!(
        (kind, product),
        (RIM_TYPEKEYBOARD, Some((0x2e8a, 0x0010))) | (RIM_TYPEMOUSE, Some((0x2e8a, 0x0011)))
    )
}

// Handle names and device ancestry stay on this worker. Never hold the
// handoff mutex while calling device APIs or accept a null trackpad handle.
fn is_usbip_device(header: &RawInputHeader) -> bool {
    let key = header.h_device as usize;
    let kind = header.dw_type;
    if key == 0 || !matches!(kind, RIM_TYPEKEYBOARD | RIM_TYPEMOUSE) {
        return false;
    }
    let now = Instant::now();
    if let Some(valid) = DEVICES.with_borrow(|cache| {
        cache
            .iter()
            .find(|&&(k, t, stamp, _)| {
                k == key && t == kind && now.duration_since(stamp) < HEARTBEAT
            })
            .map(|e| e.3)
    }) {
        return valid;
    }
    let mut chars = 512u32;
    let mut wide = [0u16; 512];
    let n = unsafe {
        GetRawInputDeviceInfoW(key, RIDI_DEVICENAME, wide.as_mut_ptr().cast(), &mut chars)
    };
    let valid = n != u32::MAX && (n as usize) < wide.len() && {
        let path = String::from_utf16_lossy(&wide[..n as usize]);
        let path = path.trim_end_matches('\0');
        expected_usb_product(
            kind,
            crate::hid::interface_id(path)
                .as_deref()
                .and_then(crate::hid::product),
        ) && crate::hid::is_usbip_hid_path(path)
    };
    DEVICES.with_borrow_mut(|cache| {
        cache.retain(|&(k, _, stamp, _)| k != key && now.duration_since(stamp) < HEARTBEAT);
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.push((key, kind, now, valid));
    });
    valid
}

unsafe extern "system" fn kb_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && CAPTURING.load(Ordering::Relaxed) {
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if (info.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) != 0 {
            let msg = wparam as u32;
            let down = match msg {
                WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
                WM_KEYUP | WM_SYSKEYUP => Some(false),
                _ => None,
            };
            if let Some(down) = down
                && info.vkCode <= 0xFE
                && let Ok(mut b) = BUF.lock()
                && CAPTURING.load(Ordering::Acquire)
            {
                b.push_event(KbmEvent::Key {
                    vk: key_code(
                        info.vkCode as u16,
                        info.scanCode as u16,
                        info.flags & 1 != 0,
                    ),
                    down,
                });
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && CAPTURING.load(Ordering::Relaxed) {
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if (info.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED)) != 0
            && let Ok(mut b) = BUF.lock()
            && CAPTURING.load(Ordering::Acquire)
        {
            let now = Instant::now();
            match wparam as u32 {
                WM_LBUTTONDOWN => b.push_event(KbmEvent::MouseBtn {
                    button: MouseButton::Left,
                    down: true,
                }),
                WM_LBUTTONUP => b.push_event(KbmEvent::MouseBtn {
                    button: MouseButton::Left,
                    down: false,
                }),
                WM_RBUTTONDOWN => b.push_event(KbmEvent::MouseBtn {
                    button: MouseButton::Right,
                    down: true,
                }),
                WM_RBUTTONUP => b.push_event(KbmEvent::MouseBtn {
                    button: MouseButton::Right,
                    down: false,
                }),
                WM_MBUTTONDOWN => b.push_event(KbmEvent::MouseBtn {
                    button: MouseButton::Middle,
                    down: true,
                }),
                WM_MBUTTONUP => b.push_event(KbmEvent::MouseBtn {
                    button: MouseButton::Middle,
                    down: false,
                }),
                WM_XBUTTONDOWN | WM_XBUTTONUP => {
                    let down = (wparam as u32) == WM_XBUTTONDOWN;
                    let which = (info.mouseData >> 16) as u16;
                    let button = if which == 2 {
                        MouseButton::Side2
                    } else {
                        MouseButton::Side1
                    };
                    b.push_event(KbmEvent::MouseBtn { button, down });
                }
                WM_MOUSEWHEEL => {
                    let delta = (info.mouseData >> 16) as i16;
                    if delta > 0 {
                        b.push_event(KbmEvent::Wheel(WheelDir::Up));
                    } else if delta < 0 {
                        b.push_event(KbmEvent::Wheel(WheelDir::Down));
                    }
                }
                WM_MOUSEHWHEEL => {
                    let delta = (info.mouseData >> 16) as i16;
                    if delta > 0 {
                        b.push_event(KbmEvent::Wheel(WheelDir::Right));
                    } else if delta < 0 {
                        b.push_event(KbmEvent::Wheel(WheelDir::Left));
                    }
                }
                WM_MOUSEMOVE => {
                    b.motion.origins |= 1;
                    if let Some((prev_t, px, py)) = b.last_ll_pt
                        && now.duration_since(prev_t) < Duration::from_millis(120)
                    {
                        b.add_delta(info.pt.x.saturating_sub(px), info.pt.y.saturating_sub(py));
                    } else {
                        b.motion.moved = true;
                    }
                    b.last_ll_pt = Some((now, info.pt.x, info.pt.y));
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

// Only these Win32 POD values are read. Check the real size copied by
// GetRawInputData, not the capacity of the reusable stack buffer.
fn packet(bytes: &[u8]) -> Option<(RawInputHeader, &[u8])> {
    let n = std::mem::size_of::<RawInputHeader>();
    let header = unsafe {
        bytes
            .get(..n)?
            .as_ptr()
            .cast::<RawInputHeader>()
            .read_unaligned()
    };
    if header.dw_size as usize != bytes.len() {
        return None;
    }
    let payload = &bytes[n..];
    let required = match header.dw_type {
        RIM_TYPEMOUSE => std::mem::size_of::<RawMouse>(),
        RIM_TYPEKEYBOARD => std::mem::size_of::<RawKeyboard>(),
        _ => return None,
    };
    Some((header, payload.get(..required)?))
}

// Steam keyboard injection can also arrive as WM_INPUT without a device.
// Share the hook's source bit so a second down/up cannot double the chip.
// Never treat device-less pointer packets (e.g. touchpads) as keyboard input.
fn synthetic_keyboard(header: &RawInputHeader) -> bool {
    header.dw_type == RIM_TYPEKEYBOARD && header.h_device.is_null()
}

fn observe_keyboard(b: &mut Buffer, payload: &[u8], bit: u16) {
    if payload.len() < std::mem::size_of::<RawKeyboard>() {
        return;
    }
    let kb = unsafe { payload.as_ptr().cast::<RawKeyboard>().read_unaligned() };
    if kb.vkey <= 0xfe {
        b.observe(
            KbmEvent::Key {
                vk: key_code(kb.vkey, kb.make_code, kb.flags & 2 != 0),
                down: kb.flags & RI_KEY_BREAK == 0,
            },
            bit,
        );
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: *mut c_void,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT_DEVICE_CHANGE {
        // Both arrival (handle reuse) and removal invalidate the old owner.
        DEVICES.with_borrow_mut(|cache| cache.retain(|&(k, _, _, _)| k != lparam as usize));
        if let Ok(mut b) = BUF.lock() {
            b.remove_device(lparam as usize);
        }
    }
    if msg == WM_INPUT && CAPTURING.load(Ordering::Acquire) {
        #[repr(align(8))]
        struct Aligned([u8; 64]);
        let mut storage = Aligned([0; 64]);
        let mut size = storage.0.len() as u32;
        let copied = unsafe {
            GetRawInputData(
                lparam as *mut c_void,
                RID_INPUT,
                storage.0.as_mut_ptr().cast(),
                &mut size,
                std::mem::size_of::<RawInputHeader>() as u32,
            )
        };
        if let Some((header, payload)) = storage.0.get(..copied as usize).and_then(packet)
            && (synthetic_keyboard(&header) || is_usbip_device(&header))
            && let Ok(mut b) = BUF.lock()
            && CAPTURING.load(Ordering::Acquire)
            && let Some(bit) = (if synthetic_keyboard(&header) {
                Some(1)
            } else {
                b.usb_bit(header.h_device as usize)
            })
        {
            if header.dw_type == RIM_TYPEMOUSE {
                let mouse = unsafe { payload.as_ptr().cast::<RawMouse>().read_unaligned() };
                let now = Instant::now();
                let slot = bit.trailing_zeros() as usize - 1;
                if (mouse.us_flags & MOUSE_MOVE_ABSOLUTE) == 0 {
                    if mouse.l_last_x != 0 || mouse.l_last_y != 0 {
                        b.motion.origins |= 2;
                        b.add_delta(mouse.l_last_x, mouse.l_last_y);
                    }
                } else {
                    if let Some((t, x, y)) = b.last_abs[slot]
                        && now.duration_since(t) < Duration::from_millis(150)
                    {
                        let dx = mouse.l_last_x.saturating_sub(x);
                        let dy = mouse.l_last_y.saturating_sub(y);
                        if dx != 0 || dy != 0 {
                            b.motion.origins |= 2;
                            b.add_delta(dx, dy);
                        }
                    } else {
                        b.motion.origins |= 2;
                        b.motion.moved = true
                    }
                    b.last_abs[slot] = Some((now, mouse.l_last_x, mouse.l_last_y));
                }
                let f = mouse.us_button_flags;
                for (i, button) in [
                    MouseButton::Left,
                    MouseButton::Right,
                    MouseButton::Middle,
                    MouseButton::Side1,
                    MouseButton::Side2,
                ]
                .into_iter()
                .enumerate()
                {
                    if f & (1 << (2 * i)) != 0 {
                        b.observe(KbmEvent::MouseBtn { button, down: true }, bit);
                    }
                    if f & (2 << (2 * i)) != 0 {
                        b.observe(
                            KbmEvent::MouseBtn {
                                button,
                                down: false,
                            },
                            bit,
                        );
                    }
                }
                let d = mouse.us_button_data as i16;
                for (mask, positive, negative) in [
                    (0x400, WheelDir::Up, WheelDir::Down),
                    (0x800, WheelDir::Right, WheelDir::Left),
                ] {
                    if f & mask != 0 && d != 0 {
                        b.observe(
                            KbmEvent::Wheel(if d > 0 { positive } else { negative }),
                            bit,
                        );
                    }
                }
            } else {
                observe_keyboard(&mut b, payload, bit);
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn sync_hooks(hwnd: *mut c_void, kb: &mut HHOOK, ms: &mut HHOOK, raw: &mut bool) {
    let want = CAPTURING.load(Ordering::Acquire);
    if *raw != want {
        let devices = [2, 6].map(|usage| RawInputDevice {
            us_usage_page: 1,
            us_usage: usage,
            dw_flags: if want {
                RIDEV_INPUTSINK | RIDEV_DEVNOTIFY
            } else {
                1
            }, // RIDEV_REMOVE
            hwnd_target: if want { hwnd } else { std::ptr::null_mut() },
        });
        if unsafe {
            RegisterRawInputDevices(
                devices.as_ptr(),
                2,
                std::mem::size_of::<RawInputDevice>() as u32,
            )
        } != 0
        {
            *raw = want;
        }
        DEVICES.with_borrow_mut(Vec::clear);
    }
    unsafe {
        if want {
            if kb.is_null() {
                *kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), std::ptr::null_mut(), 0);
            }
            if ms.is_null() {
                *ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0);
            }
        } else {
            if !kb.is_null() && UnhookWindowsHookEx(*kb) != 0 {
                *kb = std::ptr::null_mut();
            }
            if !ms.is_null() && UnhookWindowsHookEx(*ms) != 0 {
                *ms = std::ptr::null_mut();
            }
        }
    }
    READY.store(
        u8::from(!kb.is_null()) | u8::from(!ms.is_null()) << 1 | u8::from(*raw) << 2,
        Ordering::Release,
    );
}

fn worker() {
    unsafe {
        let class_name: Vec<u16> = "SISRStudioKbmSignalSink\0".encode_utf16().collect();
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.lpszClassName = class_name.as_ptr();
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            (-3isize) as *mut c_void,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut kb = std::ptr::null_mut();
        let mut ms = std::ptr::null_mut();
        let mut raw = false;
        HWND_ADDR.store(hwnd as isize, Ordering::Release);
        sync_hooks(hwnd, &mut kb, &mut ms, &mut raw);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_SYNC_HOOKS {
                sync_hooks(hwnd, &mut kb, &mut ms, &mut raw);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        HWND_ADDR.store(0, Ordering::Release);
        if !kb.is_null() {
            UnhookWindowsHookEx(kb);
        }
        if !ms.is_null() {
            UnhookWindowsHookEx(ms);
        }
        windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
    }
}

// Only the UI thread starts or changes the observer. A failed spawn, sink,
// registration or posted message can be retried at a bounded cadence.
pub(super) fn set_active(active: bool) -> u8 {
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let changed = CAPTURING.swap(active, Ordering::AcqRel) != active;
    if changed && !active {
        clear();
    }
    let ready = READY.load(Ordering::Acquire);
    if !changed && (if active { ready == 7 } else { ready == 0 }) {
        return ready;
    }
    let Ok(mut next) = NEXT.lock() else {
        return ready;
    };
    let now = Instant::now();
    if !changed && next.is_some_and(|t| now < t) {
        return ready;
    }
    *next = Some(now + HEARTBEAT);
    if active
        && WORKER
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
    {
        if std::thread::Builder::new()
            .name("kbm-output-monitor".into())
            .spawn(|| {
                worker();
                READY.store(0, Ordering::Release);
                clear();
                WORKER.store(false, Ordering::Release);
            })
            .is_err()
        {
            WORKER.store(false, Ordering::Release);
        }
    } else {
        let h = HWND_ADDR.load(Ordering::Acquire);
        if h != 0 {
            unsafe {
                PostMessageW(h as *mut c_void, WM_SYNC_HOOKS, 0, 0);
            }
        }
    }
    if active { ready } else { 0 }
}

pub(super) fn clear() {
    if let Ok(mut b) = BUF.lock() {
        b.invalidate();
    }
}

pub(super) fn drain(out: &mut Vec<KbmEvent>) -> Drain {
    BUF.lock().map(|mut b| b.take(out)).unwrap_or(Drain {
        reset: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_packets_require_actual_length_and_supported_device() {
        let mut bytes = [0u8; 65];
        let data = &mut bytes[1..];
        for (kind, len) in [(RIM_TYPEKEYBOARD, 40usize), (RIM_TYPEMOUSE, 48)] {
            data[..4].copy_from_slice(&kind.to_le_bytes());
            data[4..8].copy_from_slice(&(len as u32).to_le_bytes());
            for n in 0..=64 {
                assert_eq!(packet(&data[..n]).is_some(), n == len);
            }
            data[4..8].copy_from_slice(&30u32.to_le_bytes());
            assert!(packet(&data[..30]).is_none());
        }
        assert!(!expected_usb_product(1, Some((0x2e8a, 0x0011))));
        assert!(!expected_usb_product(0, Some((0x045e, 0x028e))));
        assert!(expected_usb_product(1, Some((0x2e8a, 0x0010))));
        assert!(expected_usb_product(0, Some((0x2e8a, 0x0011))));
    }

    #[test]
    fn steam_keyboard_raw_fallback_shares_hook_and_ignores_physical_devices() {
        let mut bytes = [0u8; 40];
        bytes[..4].copy_from_slice(&RIM_TYPEKEYBOARD.to_le_bytes());
        bytes[4..8].copy_from_slice(&40u32.to_le_bytes());
        let (mut header, _) = packet(&bytes).unwrap();
        assert!(synthetic_keyboard(&header));
        header.dw_type = RIM_TYPEMOUSE;
        assert!(!synthetic_keyboard(&header));
        header.dw_type = RIM_TYPEKEYBOARD;
        header.h_device = std::ptr::dangling_mut();
        assert!(!synthetic_keyboard(&header));
        let mut b = Buffer::new();
        for digit in 1..=4u8 {
            bytes[30] = b'0' + digit;
            for down in [true, false] {
                bytes[26] = u8::from(!down);
                if digit % 2 == 0 {
                    b.push_event(KbmEvent::Key { vk: bytes[30].into(), down });
                }
                observe_keyboard(&mut b, packet(&bytes).unwrap().1, 1);
            }
        }
        let mut events = Vec::new();
        b.take(&mut events);
        assert_eq!(events.len(), 8);
        assert_eq!(b.held_mask(), 0);
    }

    #[test]
    fn ignored_ime_events_cannot_claim_another_devices_visible_key() {
        let mut b = Buffer::new();
        let mut events = Vec::new();
        b.observe(KbmEvent::Key { vk: 13, down: true }, 2);
        for vk in [0, 0xe7, 0xff, 0x100, u16::MAX] {
            for down in [true, false] {
                b.push_event(KbmEvent::Key { vk, down });
            }
        }
        assert_eq!(b.take(&mut events).origins, 2);
        assert_eq!(events, [KbmEvent::Key { vk: 13, down: true }]);
    }

    #[test]
    fn extended_keys_keep_separate_press_and_release_identity() {
        assert_eq!(key_code(13, 28, false), 13);
        assert_eq!(key_code(13, 28, true), 0x10d);
        assert_eq!(key_code(0x10, 0x36, false), 0xa1);
        assert_eq!(key_code(0x11, 0x1d, true), 0xa3);
        assert_eq!(key_code(0x12, 0x38, false), 0xa4);
        let mut b = Buffer::new();
        let mut v = Vec::new();
        b.push_event(KbmEvent::Key { vk: 13, down: true });
        b.observe(KbmEvent::Key { vk: 13, down: true }, 2);
        b.observe(
            KbmEvent::Key {
                vk: 13,
                down: false,
            },
            2,
        );
        assert_eq!(b.take(&mut v).origins, 3);
        assert_eq!(v, [KbmEvent::Key { vk: 13, down: true }]);
        b.push_event(KbmEvent::Key {
            vk: 13,
            down: false,
        });
        b.take(&mut v);
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn modifiers_and_device_loss_reconcile_in_the_visible_history() {
        let mut b = Buffer::new();
        let mut history = super::super::History::default();
        let key = |vk, down| KbmEvent::Key { vk, down };
        let consume = |b: &mut Buffer, h: &mut super::super::History| {
            let mut v = vec![];
            let d = b.take(&mut v);
            for e in v {
                h.apply_kbm_event(e, Instant::now());
            }
            d.origins
        };
        let usb = b.usb_bit(123).unwrap();
        let other = b.usb_bit(456).unwrap();
        assert_ne!(usb, other);
        for vk in 0x10..=0x12 {
            let left = 0xa0 + (vk - 0x10) * 2;
            b.push_event(key(left, true));
            b.observe(key(left + 1, true), usb);
            assert_eq!(consume(&mut b, &mut history), 3);
            b.push_event(key(vk, false));
            consume(&mut b, &mut history);
            assert!(!history.is_vk_held(left as usize));
            assert!(history.is_vk_held(left as usize + 1));
            b.observe(key(vk, false), usb);
            consume(&mut b, &mut history);
            assert!(!history.is_vk_held(left as usize + 1));
            b.observe(key(vk, true), usb);
            b.observe(key(left, false), usb);
            consume(&mut b, &mut history);
            assert!(!history.is_vk_held(vk as usize));
        }
        b.observe(key(87, true), usb);
        b.observe(key(87, true), other);
        b.observe(
            KbmEvent::MouseBtn {
                button: MouseButton::Left,
                down: true,
            },
            usb,
        );
        b.push_event(key(32, true));
        consume(&mut b, &mut history);
        assert_eq!(consume(&mut b, &mut history), 3); // no events while held
        DEVICES.with_borrow_mut(|v| v.clear());
        b.remove_device(123);
        consume(&mut b, &mut history);
        assert!(!history.mouse_btn_held[0]);
        assert!(history.is_vk_held(87) && history.is_vk_held(32));
        b.remove_device(456);
        consume(&mut b, &mut history);
        assert!(!history.is_vk_held(87) && history.is_vk_held(32));
        assert_eq!(consume(&mut b, &mut history), 1);
        b.push_event(key(32, false));
        consume(&mut b, &mut history);
        assert!(!history.items.iter().any(|i| i.chip.held));
    }

    #[test]
    fn bounded_queue_reconciles_held_keys_after_overflow_and_motion_cancellation() {
        let mut b = Buffer::new();
        let w = |down| KbmEvent::Key { vk: 87, down };
        for _ in 0..1000 {
            b.push_event(w(true));
        }
        assert_eq!(b.events.len(), 1);
        b.push_event(KbmEvent::MouseBtn {
            button: MouseButton::Left,
            down: true,
        });
        b.push_event(w(false));
        for _ in 0..300 {
            b.push_event(KbmEvent::Wheel(WheelDir::Right));
        }
        b.add_delta(2, 0);
        b.add_delta(-2, 0);
        let mut v = Vec::new();
        let d = b.take(&mut v);
        assert!(d.reset && d.moved && d.dx == 0);
        assert_eq!(v.len(), QUEUE_LIMIT + 1);
        assert_eq!(
            v.last(),
            Some(&KbmEvent::MouseBtn {
                button: MouseButton::Left,
                down: true
            })
        );
        assert!(!v.contains(&w(true)));
        b.invalidate();
        v.clear();
        assert!(b.take(&mut v).reset);
        assert!(v.is_empty());
    }
}
