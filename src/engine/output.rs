//! Versioned, little-endian snapshots of *completed* local VIIPER writes.
//! See relay/overlay/SISR/input/viiperdevice/studio_reports.go. The UI never
//! waits for SDL or a JSON snapshot, and no pointer is retained by the DLL.

const SIZE: usize = 24;
const CAP: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Report {
    pub model: i32,
    pub mapped: bool,
    pub overflow: bool,
    pub generation: u32,
    pub serial: u32,
    pub keys: u32,
    pub axes: crate::stick::Axes,
}

impl Report {
    pub fn cursor(self) -> u64 {
        (u64::from(self.generation) << 32) | u64::from(self.serial)
    }

    pub(crate) fn read(b: &[u8]) -> Option<Self> {
        let b: &[u8; SIZE] = b.try_into().ok()?;
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let keys = word(12);
        let allowed = match b[1] {
            1 => 0x1ffff,
            2 => 0x3ffff | (3 << 23),
            3 => 0xfffff | (1 << 25),
            4 => 0x3ffff | (7 << 22),
            5 => 0x1ff_ffff,
            6 => 0x3ffff,
            _ => return None,
        };
        if b[0] != 1 || b[2] & !3 != 0 || b[3] != 0 || word(4) == 0 || keys & !allowed != 0 {
            return None;
        }
        Some(Self {
            model: i32::from(b[1]),
            mapped: b[2] & 1 != 0,
            overflow: b[2] & 2 != 0,
            generation: word(4),
            serial: word(8),
            keys,
            axes: std::array::from_fn(|i| i16::from_le_bytes([b[16 + i * 2], b[17 + i * 2]])),
        })
    }
}

pub(crate) struct Reports {
    data: [u8; SIZE * CAP],
    len: usize,
    pub last: Report,
}

impl Reports {
    fn parse(data: [u8; SIZE * CAP], n: i32) -> Option<Self> {
        let len = usize::try_from(n).ok()?;
        let bytes = data.get(..len)?;
        if bytes.is_empty() || !len.is_multiple_of(SIZE) {
            return None;
        }
        let mut chunks = bytes.chunks_exact(SIZE);
        let mut last = Report::read(chunks.next()?)?;
        for b in chunks {
            let r = Report::read(b)?;
            if r.generation != last.generation
                || r.model != last.model
                || r.mapped != last.mapped
                || r.overflow != last.overflow
                || r.serial != last.serial.wrapping_add(1)
            {
                return None;
            }
            last = r;
        }
        Some(Self { data, len, last })
    }
    pub(crate) fn from_pipe<'a>(frames: impl Iterator<Item = &'a [u8; SIZE]>) -> Option<Self> {
        let mut data = [0; SIZE * CAP];
        let mut len = 0;
        for (dst, frame) in data.chunks_exact_mut(SIZE).zip(frames) {
            dst.copy_from_slice(frame);
            len += SIZE;
        }
        Self::parse(data, len as i32)
    }
    pub fn read(cursor: u64) -> Option<Self> {
        let api = super::load().ok()?;
        let mut buf = [0; SIZE * CAP];
        // The verified DLL only writes synchronously to the supplied slice.
        let n = unsafe { (api.read_output)(buf.as_mut_ptr(), buf.len() as i32, cursor) };
        Self::parse(buf, n)
    }
    pub fn iter(&self) -> impl Iterator<Item = Report> + '_ {
        self.data[..self.len]
            .chunks_exact(SIZE)
            .filter_map(Report::read)
    }

    // Used exclusively by the offline UI replay and tests. Drive the same
    // decoder as the DLL. No live monitor path synthesizes a report.
    pub(crate) fn replay(model: u8, id: u32, frames: &[(u32, crate::stick::Axes)]) -> Option<Self> {
        let mut data = [0; SIZE * CAP];
        if frames.len() > CAP {
            return None;
        }
        for (i, (keys, axes)) in frames.iter().enumerate() {
            let b = &mut data[i * SIZE..][..SIZE];
            b[0] = 1;
            b[1] = model;
            b[2] = 1;
            b[4..8].copy_from_slice(&id.to_le_bytes());
            b[8..12].copy_from_slice(&(i as u32 + 1).to_le_bytes());
            b[12..16].copy_from_slice(&keys.to_le_bytes());
            for (dst, v) in b[16..].chunks_exact_mut(2).zip(axes) {
                dst.copy_from_slice(&v.to_le_bytes());
            }
        }
        Self::parse(data, (frames.len() * SIZE) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_matches_all_six_viiper_codecs() {
        // Same vectors as TestStudioReportStream, without using a C struct layout.
        for (model, extra) in [
            (1, 0),
            (2, 1 << 17 | 1 << 23),
            (3, 1 << 18 | 1 << 25),
            (4, 1 << 22),
            (5, 1 << 19 | 1 << 20 | 1 << 24),
            (6, 1 << 17),
        ] {
            let keys = 1 | 1 << 5 | 1 << 11 | 1 << 15 | extra;
            let axes = [-16384, -16384, 8192, 8192];
            let reports = Reports::replay(model, 9, &[(keys, axes), (0, [0; 4])]).unwrap();
            let r = reports.iter().next().unwrap();
            assert_eq!(r.model, model as i32);
            assert_eq!(r.keys, keys);
            assert_eq!(r.axes, axes);
            assert_eq!(r.cursor(), 9 << 32 | 1);
            assert_eq!(reports.last.keys, 0);
            assert_eq!(reports.last.cursor(), 9 << 32 | 2);
        }
    }

    #[test]
    fn rejects_partial_corrupt_and_cross_session_reports() {
        let data = Reports::replay(1, 12, &[(1, [0; 4]), (0, [0; 4])])
            .unwrap()
            .data;
        for n in [-1, 0, 1, 23, 25, 47, 1537, i32::MAX] {
            assert!(Reports::parse(data, n).is_none());
        }
        for (offset, other) in [
            (0, 2),
            (1, 8),
            (2, 4),
            (3, 1),
            (4, 0),
            (15, 128),
            (SIZE + 1, 2),
            (SIZE + 2, 0),
            (SIZE + 4, 13),
            (SIZE + 8, 4),
        ] {
            let mut bad = data;
            bad[offset] = other;
            assert!(Reports::parse(bad, 48).is_none(), "{offset}");
        }
        let mut overflow = data;
        overflow[2] = 3;
        overflow[SIZE + 2] = 3;
        overflow[8..12].fill(255);
        overflow[SIZE + 8..SIZE + 12].fill(0);
        assert!(Reports::parse(overflow, 48).unwrap().last.overflow);
    }
}
