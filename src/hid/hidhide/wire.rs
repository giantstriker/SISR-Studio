//! Explicit, little-endian v2 ABI. Never cast driver bytes to Rust structures.
use super::Result;

pub const MAX: usize = 65_536;
pub const VERSION: u32 = 2;
const HEADER: usize = 32;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub revision: u64,
    pub active: bool,
    pub pads: Vec<String>,
    pub apps: Vec<String>,
}

fn validate(items: &[String], pads: bool) -> Result<()> {
    if items.len() > 64 {
        return Err("每份列表最多 64 项".into());
    }
    for (i, item) in items.iter().enumerate() {
        let key = item.to_uppercase();
        if key.contains(['*', '?', '/', ':', '"', '<', '>', '|'])
            || key.chars().any(char::is_control)
            || items[..i].iter().any(|s| s.to_uppercase() == key)
        {
            return Err("规则路径重复或包含无效字符".into());
        }
        let n = item.encode_utf16().count();
        if pads {
            if n > 199
                || !key.starts_with("HID\\")
                || key.split('\\').count() != 3
                || key.split('\\').any(str::is_empty)
            {
                return Err("无效的手柄实例 ID".into());
            }
        } else if n > 1023
            || !key.starts_with("\\DEVICE\\")
            || !key.ends_with(".EXE")
            || key.split('\\').count() < 4
            || key[1..].split('\\').any(|s| matches!(s, "" | "." | ".."))
        {
            return Err("无效的应用 NT 路径".into());
        }
    }
    Ok(())
}

fn multi(items: &[String]) -> Vec<u8> {
    let mut result = Vec::new();
    for item in items {
        for c in item.encode_utf16().chain([0]) {
            result.extend(c.to_le_bytes());
        }
    }
    if result.is_empty() {
        result.extend([0; 2]);
    }
    result.extend([0; 2]);
    result
}

fn strings(bytes: &[u8]) -> Result<Vec<String>> {
    if bytes.len() < 4 || bytes.len() % 2 != 0 || !bytes.ends_with(&[0; 4]) {
        return Err("驱动列表缺少双空终止符".into());
    }
    if bytes.len() == 4 {
        return Ok(Vec::new());
    }
    let words: Vec<u16> = bytes[..bytes.len() - 4]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    words
        .split(|w| *w == 0)
        .map(|s| String::from_utf16(s).map_err(|_| "驱动路径编码无效".into()))
        .collect()
}

impl Rules {
    pub fn validate(&self) -> Result<()> {
        let empty = self.pads.is_empty() && self.apps.is_empty();
        if !(empty && !self.active) && (self.pads.len() != 1 || self.apps.is_empty()) {
            return Err("每个会话只允许一只手柄和至少一个应用，释放时应停用并清空两份列表".into());
        }
        validate(&self.pads, true)?;
        validate(&self.apps, false)
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let pads = multi(&self.pads);
        let apps = multi(&self.apps);
        let size = HEADER + pads.len() + apps.len();
        if size > MAX {
            return Err("规则总长度超过 64 KiB".into());
        }
        let mut out = Vec::with_capacity(size);
        out.extend(VERSION.to_le_bytes());
        out.extend((size as u32).to_le_bytes());
        out.extend(self.revision.to_le_bytes());
        out.extend(u32::from(self.active).to_le_bytes());
        out.extend((pads.len() as u32).to_le_bytes());
        out.extend((apps.len() as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(pads);
        out.extend(apps);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if !(HEADER..=MAX).contains(&bytes.len()) {
            return Err("驱动快照长度异常".into());
        }
        let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let (pads, apps) = (word(20), word(24));
        if word(0) != VERSION as usize
            || word(4) != bytes.len()
            || word(16) > 1
            || word(28) != 0
            || pads > MAX
            || apps > MAX
            || HEADER + pads + apps != bytes.len()
        {
            return Err("驱动快照版本或字段不匹配".into());
        }
        let rules = Self {
            revision: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            active: word(16) == 1,
            pads: strings(&bytes[HEADER..HEADER + pads])?,
            apps: strings(&bytes[HEADER + pads..])?,
        };
        rules.validate()?;
        Ok(rules)
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Rules {
    Rules {
        revision: 0x100_0000_0001,
        active: true,
        pads: vec![r"HID\VID_054C&PID_09CC\123".into()],
        apps: vec![
            r"\Device\HarddiskVolume3\手柄工具.exe".into(),
            r"\Device\HarddiskVolume3\Steam\steam.exe".into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_and_utf16_wire_layout() {
        let empty = Rules::default().encode().unwrap();
        assert_eq!(empty.len(), 40);
        assert_eq!(
            &empty[20..],
            &[4, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(Rules::decode(&empty).unwrap(), Rules::default());
        let data = sample().encode().unwrap();
        assert_eq!(Rules::decode(&data).unwrap(), sample());
    }
    #[test]
    fn no_legacy_packets_or_invalid_leases() {
        let mut v1 = sample().encode().unwrap();
        v1[0] = 1;
        assert!(Rules::decode(&v1).is_err());
        let mut r = sample();
        r.active = false;
        assert!(r.encode().is_ok());
        r.pads.push(r"HID\VID_1234&PID_1234\A".into());
        assert!(r.encode().is_err());
        r.pads.clear();
        assert!(r.encode().is_err());
        r = sample();
        r.apps.clear();
        r.active = false;
        assert!(r.encode().is_err());
    }
    #[test]
    fn untrusted_data_fails_closed() {
        let data = sample().encode().unwrap();
        for i in 0..data.len() {
            assert!(Rules::decode(&data[..i]).is_err());
        }
        for i in [0, 4, 16, 20, 24, 28, data.len() - 1] {
            let mut bad = data.clone();
            bad[i] = 255;
            assert!(Rules::decode(&bad).is_err());
        }
        assert!(strings(&[0, 216, 0, 0, 0, 0]).is_err());
        assert!(strings(&[0, 0, 0, 0, 0]).is_err());
    }
    #[test]
    fn reject_empty_active_rules_duplicates_wildcards_and_oversize() {
        assert!(
            Rules {
                active: true,
                ..Default::default()
            }
            .encode()
            .is_err()
        );
        let mut rules = sample();
        rules.pads.push(r"hid\vid_054c&pid_09cc\123".into());
        assert!(rules.encode().is_err());
        for item in [
            "",
            "x\0.exe",
            r"\Device\Volume\*.exe",
            r"\Device\Volume\..\foo.exe",
            "foo.exe",
        ] {
            let mut r = sample();
            r.apps[0] = item.to_owned();
            assert!(r.encode().is_err());
        }
        let mut r = sample();
        r.apps = (0..64)
            .map(|i| format!("\\Device\\X\\{i}{}.exe", "a".repeat(600)))
            .collect();
        assert!(r.encode().is_err());
    }
}
