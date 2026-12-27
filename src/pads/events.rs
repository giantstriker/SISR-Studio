//! The UI uses its own StudioPads.dll instance. Consume its controller queue,
//! never the Go engine's SDL3.dll queue. Snapshots are authoritative for holds,
//! while a button that went down and up between two snapshots is still visible.
use super::*;

const JOYSTICK_FIRST: u32 = 0x600;
const AXIS: u32 = 0x650;
const DOWN: u32 = 0x651;
const ADDED: u32 = 0x653;
const REMOVED: u32 = 0x654;
const REMAPPED: u32 = 0x655;
const STEAM_CHANGED: u32 = 0x65b;
const GAMEPAD_LAST: u32 = 0x65d;
const GET: i32 = 2;
const MAX_DEVICES: usize = 32;
const BATCH: usize = 64;

// SDL3 SDL_Event is 128 bytes. Read bytes instead of casting a tagged union.
// Common header: type/reserved/timestamp. Button/axis: which, index at offset 20.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub(super) struct Event([u8; 128]);
pub(super) type Peep = unsafe extern "C" fn(*mut Event, i32, i32, u32, u32) -> i32;
pub(super) type Flush = unsafe extern "C" fn(u32, u32);

#[derive(Default)]
pub(super) struct Events {
    down: Vec<(u32, u32)>,
    pub rescan: bool,
}
impl Events {
    pub(super) fn collect(&mut self, peep: Peep, flush: Flush, visible: bool) {
        self.down.clear();
        self.rescan = false;
        // A high-frequency joystick can otherwise fill the local SDL queue
        // even when this view is hidden. No window or keyboard messages here.
        unsafe { flush(JOYSTICK_FIRST, AXIS - 1) };
        let mut data = [Event([0; 128]); BATCH];
        for _ in 0..8 {
            let n = unsafe { peep(data.as_mut_ptr(), BATCH as i32, GET, AXIS, GAMEPAD_LAST) };
            if !(0..=BATCH as i32).contains(&n) {
                break;
            }
            for e in &data[..n as usize] {
                self.accept(&e.0, visible);
            }
            if n < BATCH as i32 {
                return;
            }
        }
        // Never replay a stale queue after a UI stall. The snapshot following
        // this call resynchronizes held and released controls immediately.
        unsafe { flush(AXIS, GAMEPAD_LAST) };
        self.rescan = true;
        self.down.clear();
    }
    fn accept(&mut self, b: &[u8; 128], visible: bool) {
        let word = |i: usize| u32::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let event = word(0);
        let id = word(16);
        if id == 0 {
            return;
        }
        if matches!(event, ADDED | REMOVED | REMAPPED | STEAM_CHANGED) {
            self.rescan = true;
            self.down.retain(|&(which, _)| which != id);
            return;
        }
        if !visible {
            return;
        }
        let bit = match (event, b[20]) {
            (DOWN, i @ 0..=21) => 1u32 << i,
            (AXIS, i @ 4..=5) if i16::from_ne_bytes([b[24], b[25]]) > 8000 => 1u32 << (i + 26),
            _ => return,
        };
        if let Some((_, v)) = self.down.iter_mut().find(|(which, _)| *which == id) {
            *v |= bit;
        } else if self.down.len() < MAX_DEVICES {
            self.down.push((id, bit));
        }
    }
    pub(super) fn for_id(&self, id: u32) -> u32 {
        self.down
            .iter()
            .find(|(which, _)| *which == id)
            .map_or(0, |p| p.1)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pulses {
    pub keys: u32,
    pub extra: u32,
}
impl Pulses {
    pub(super) fn from_buttons(buttons: u32, mode: i32, physical: bool) -> Self {
        let bit = |n: u32| (buttons >> n) & 1;
        let mut keys = buttons & 0x7fff | ((buttons >> 30) << 15);
        let mut extra = bit(17) | bit(16) << 1 | bit(19) << 2 | bit(18) << 3;
        if mode == 0 {
            keys |= bit(15) << 17;
            if !physical {
                extra = 0;
            }
        } else if mode == 1 {
            keys |= bit(20) << 17;
            extra |= bit(15) << 4;
        } else if mode == 2 {
            if physical {
                extra |= bit(21) << 5 | bit(15) << 6;
            } else {
                keys |= bit(15) << 17;
                extra |= bit(21) << 7;
            }
        }
        if physical {
            extra <<= 5;
        }
        Self { keys, extra }
    }
    pub fn overlay(self, mut keys: [bool; 18]) -> [bool; 18] {
        for (n, k) in keys.iter_mut().enumerate() {
            *k |= self.keys & (1 << n) != 0;
        }
        keys
    }
}
impl Pads {
    pub(crate) fn physical_pulses(&self, mode: i32) -> Pulses {
        // Raw HID already retained changes between snapshots. Never merge
        // unverified Steam/XInput slots, source A, or two different devices.
        if self.raw_present || crate::hid::mapped::source_bridge() {
            return Pulses::default();
        }
        let mut native = self.devices.iter().filter(|d| d.physical);
        let Some(dev) = native.next() else {
            return Pulses::default();
        };
        if native.next().is_some() {
            return Pulses::default();
        }
        Pulses::from_buttons(self.events.for_id(dev.id), mode, true)
    }
}

// Run inside --smoke with SDL_INIT_EVENTS only. Exercise the packaged DLL's
// ABI and queue, without attaching a joystick or sending OS input.
pub(crate) fn verify_event_queue() -> Result<(), String> {
    let l = crate::engine::library("Engine/StudioPads.dll")?;
    unsafe {
        let init = l
            .get::<unsafe extern "C" fn(u32) -> bool>(b"SDL_InitSubSystem\0")
            .map_err(|e| e.to_string())?;
        let quit = l
            .get::<unsafe extern "C" fn(u32)>(b"SDL_QuitSubSystem\0")
            .map_err(|e| e.to_string())?;
        let push = l
            .get::<unsafe extern "C" fn(*mut Event) -> bool>(b"SDL_PushEvent\0")
            .map_err(|e| e.to_string())?;
        let peep = *l
            .get::<Peep>(b"SDL_PeepEvents\0")
            .map_err(|e| e.to_string())?;
        let flush = *l
            .get::<Flush>(b"SDL_FlushEvents\0")
            .map_err(|e| e.to_string())?;
        const EVENTS: u32 = 0x4000;
        if !init(EVENTS) {
            return Err("SDL events init".into());
        }
        let mut events = Events::default();
        let id = 0x2222_0001u32;
        let mut ok = true;
        for (ty, index) in [(DOWN, 9u8), (DOWN + 1, 9), (AXIS, 4), (AXIS, 4)] {
            let mut e = Event([0; 128]);
            e.0[..4].copy_from_slice(&ty.to_ne_bytes());
            e.0[16..20].copy_from_slice(&id.to_ne_bytes());
            e.0[20] = index;
            e.0[21] = u8::from(ty == DOWN);
            if ty == AXIS {
                e.0[24..26].copy_from_slice(&16384i16.to_ne_bytes());
            }
            ok &= push(&mut e);
        }
        events.collect(peep, flush, true);
        ok &= events.for_id(id) == 1 << 9 | 1 << 30;
        events.collect(peep, flush, true);
        ok &= events.for_id(id) == 0;
        quit(EVENTS);
        if !ok {
            return Err("SDL short-tap FIFO did not round trip".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(kind: u32, id: u32, index: u8, value: i16) -> [u8; 128] {
        let mut b = [0; 128];
        b[..4].copy_from_slice(&kind.to_ne_bytes());
        b[16..20].copy_from_slice(&id.to_ne_bytes());
        b[20] = index;
        b[24..26].copy_from_slice(&value.to_ne_bytes());
        b
    }
    #[test]
    fn short_taps_are_scoped_to_one_live_instance_and_the_right_brand() {
        assert_eq!(std::mem::size_of::<Event>(), 128);
        let mut events = Events::default();
        for b in [
            input(DOWN, 1, 0, 0),
            input(DOWN + 1, 1, 0, 0),
            input(AXIS, 1, 5, 24000),
            input(AXIS, 1, 5, 0),
            input(DOWN, 2, 15, 0),
            input(DOWN, 2, 21, 0),
        ] {
            events.accept(&b, true);
        }
        let one = Pulses::from_buttons(events.for_id(1), 0, true);
        assert_eq!(one.keys, 1 | (1 << 16));
        let two = events.for_id(2);
        assert_eq!(Pulses::from_buttons(two, 0, true).keys, 1 << 17);
        assert_eq!(
            Pulses::from_buttons(two, 2, true),
            Pulses {
                keys: 0,
                extra: 3 << 10
            }
        );
        assert_eq!(
            Pulses::from_buttons(two, 2, false),
            Pulses {
                keys: 1 << 17,
                extra: 1 << 7
            }
        );
        assert_eq!(
            Pulses::from_buttons(two, 1, true),
            Pulses {
                keys: 0,
                extra: 1 << 9
            }
        );
        for ty in [STEAM_CHANGED, REMAPPED, REMOVED, ADDED] {
            events.accept(&input(DOWN, 2, 0, 0), true);
            events.accept(&input(ty, 2, 0, 0), true);
            assert_eq!(events.for_id(2), 0);
            assert!(events.rescan);
            assert_ne!(events.for_id(1), 0);
        }
        events.accept(&input(DOWN, 3, 0, 0), false);
        events.accept(&input(DOWN, 3, 255, 0), true);
        assert_eq!(events.for_id(3), 0);
    }
}
