//! Per-VDF and per-Action-Set sidecar profile storage (`Data/ms_profiles/<key>.json`)
//! plus zero-latency VDF action-set / layer switch tracking for the MS gyro engine.
use super::MsGyroConfig;
use crate::profile::Profile;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq)]
pub struct VdfMsProfile {
    pub default: MsGyroConfig,
    /// Optional independent MS curves keyed by Steam Action Set / Layer preset ID ("1", "2", ...).
    pub sets: BTreeMap<String, MsGyroConfig>,
}

impl Default for VdfMsProfile {
    fn default() -> Self {
        Self {
            default: MsGyroConfig::default(),
            sets: BTreeMap::new(),
        }
    }
}

impl VdfMsProfile {
    pub fn from_default(default: MsGyroConfig) -> Self {
        Self {
            default,
            sets: BTreeMap::new(),
        }
    }

    pub fn resolve(&self, set_id: &str) -> &MsGyroConfig {
        if set_id != "0"
            && let Some(cfg) = self.sets.get(set_id)
        {
            return cfg;
        }
        &self.default
    }

    pub fn resolve_layered(&self, base_set_id: &str, active_layers: &[String]) -> &MsGyroConfig {
        for layer_id in active_layers.iter().rev() {
            if let Some(cfg) = self.sets.get(layer_id) {
                return cfg;
            }
        }
        self.resolve(base_set_id)
    }

    pub fn has_set_override(&self, set_id: &str) -> bool {
        set_id != "0" && self.sets.contains_key(set_id)
    }

    pub fn to_json(&self) -> Value {
        let mut sets_map = serde_json::Map::new();
        for (id, cfg) in &self.sets {
            if id != "0" {
                sets_map.insert(id.clone(), cfg.to_json());
            }
        }
        json!({
            "version": 2,
            "default": self.default.to_json(),
            "sets": Value::Object(sets_map),
        })
    }

    pub fn from_json(v: &Value) -> Self {
        if v.get("default").is_some_and(Value::is_object) {
            let default = MsGyroConfig::from_json(&v["default"]);
            let mut sets = BTreeMap::new();
            if let Some(obj) = v.get("sets").and_then(Value::as_object) {
                for (id, cfg_val) in obj {
                    if id != "0" && cfg_val.is_object() {
                        sets.insert(id.clone(), MsGyroConfig::from_json(cfg_val));
                    }
                }
            }
            Self { default, sets }
        } else {
            // Backward compatibility with legacy single-config JSON
            Self {
                default: MsGyroConfig::from_json(v),
                sets: BTreeMap::new(),
            }
        }
    }
}

pub fn profiles_dir(root: &Path) -> PathBuf {
    root.join("Data").join("ms_profiles")
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h = 0x811c_9dc5u32;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn sanitize_part(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars().take(max_chars) {
        if ch.is_control() || "\\/:*?\"<>|".contains(ch) {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches([' ', '.']);
    if trimmed.is_empty() {
        "layout".into()
    } else {
        trimmed.to_owned()
    }
}

/// Stable, human-readable, collision-free sidecar key derived from `(parent_folder, file_stem)`.
/// Identical game folder + VDF filename always resolves to the same sidecar across backups/restores.
pub fn vdf_profile_key(vdf_path: &Path) -> String {
    let folder = vdf_path
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .unwrap_or("local");
    let stem = vdf_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("layout");
    let canonical = format!("{}/{}", folder.to_lowercase(), stem.to_lowercase());
    let hash = fnv1a_32(canonical.as_bytes());
    format!(
        "{}__{}__{hash:08x}",
        sanitize_part(folder, 24),
        sanitize_part(stem, 48)
    )
}

pub fn sidecar_path_for(root: &Path, key: &str) -> PathBuf {
    profiles_dir(root).join(format!("{key}.json"))
}

pub fn load_sidecar_at(root: &Path, key: &str) -> Option<VdfMsProfile> {
    let path = sidecar_path_for(root, key);
    let text = fs::read_to_string(path).ok()?;
    let val = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok()?;
    Some(VdfMsProfile::from_json(&val))
}

pub fn save_sidecar_at(root: &Path, key: &str, profile: &VdfMsProfile) -> Result<(), String> {
    let dir = profiles_dir(root);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("{key}.json"));
    let tmp = dir.join(format!("{key}.tmp"));
    let text = serde_json::to_string_pretty(&profile.to_json()).map_err(|e| e.to_string())?;
    fs::write(&tmp, text)
        .and_then(|_| fs::rename(&tmp, &dest))
        .map_err(|e| e.to_string())
}

pub fn copy_sidecar_at(root: &Path, src_vdf: &Path, dst_vdf: &Path) -> Result<bool, String> {
    let src_key = vdf_profile_key(src_vdf);
    let dst_key = vdf_profile_key(dst_vdf);
    if src_key == dst_key {
        return Ok(false);
    }
    let Some(prof) = load_sidecar_at(root, &src_key) else {
        return Ok(false);
    };
    save_sidecar_at(root, &dst_key, &prof)?;
    Ok(true)
}

/// Copy just the matching MS profile for a single-layout snapshot.
pub(crate) fn backup_one_sidecar(root: &Path, snap: &Path, path: &Path) -> Result<usize, String> {
    let name = format!("{}.json", vdf_profile_key(path));
    let src = profiles_dir(root).join(&name);
    if !src.try_exists().map_err(|e| e.to_string())? { return Ok(0); }
    let dst = snap.join("ms_profiles");
    fs::create_dir(&dst).map_err(|e| e.to_string())?;
    fs::copy(src, dst.join(name)).map_err(|e| e.to_string())?;
    Ok(1)
}

/// Copy all VDF MS sidecar files into `<snap_dir>/ms_profiles/` during snapshot backup.
pub fn backup_sidecars_to_snapshot(root: &Path, snap_dir: &Path) -> Result<usize, String> {
    let src_dir = profiles_dir(root);
    if !src_dir.is_dir() {
        return Ok(0);
    }
    let mut copied = 0usize;
    let dst_dir = snap_dir.join("ms_profiles");
    let Ok(entries) = fs::read_dir(&src_dir) else {
        return Ok(0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
            if let Some(name) = path.file_name() {
                fs::copy(&path, dst_dir.join(name)).map_err(|e| e.to_string())?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

/// Read the matching settings before restore confirmation. A pre-restore
/// backup can rotate this whole snapshot into the archive.
pub(crate) fn snapshot_sidecar(
    snap_dir: &Path,
    target_vdf: &Path,
) -> Result<Option<VdfMsProfile>, String> {
    let key = vdf_profile_key(target_vdf);
    let src = snap_dir.join("ms_profiles").join(format!("{key}.json"));
    if !crate::catalog::snapshot::safe_path(&src) {
        return Err("快照中的陀螺仪配置路径无效".into());
    }
    if !src.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let text = fs::read_to_string(&src).map_err(|e| e.to_string())?;
    let val = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
        .map_err(|e| e.to_string())?;
    if !val.is_object() {
        return Err("快照中的陀螺仪配置无效".into());
    }
    Ok(Some(VdfMsProfile::from_json(&val)))
}

/// Copy a sidecar from a snapshot VDF (`snap_src_vdf` mapped via its original folder ID) to a pasted target VDF.
pub fn copy_sidecar_from_snapshot(
    root: &Path,
    snap_dir: &Path,
    original_folder_id: &str,
    snap_vdf: &Path,
    dst_vdf: &Path,
) -> Result<bool, String> {
    let Some(file_name) = snap_vdf.file_name() else {
        return Ok(false);
    };
    let virtual_orig = Path::new(original_folder_id).join(file_name);
    let src_key = vdf_profile_key(&virtual_orig);
    let src = snap_dir.join("ms_profiles").join(format!("{src_key}.json"));
    if !src.is_file() {
        return Ok(false);
    }
    let text = fs::read_to_string(&src).map_err(|e| e.to_string())?;
    let val = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
        .map_err(|e| e.to_string())?;
    let dst_key = vdf_profile_key(dst_vdf);
    save_sidecar_at(root, &dst_key, &VdfMsProfile::from_json(&val))?;
    Ok(true)
}

/// Copy a sidecar from either a live VDF or a snapshot VDF into `<dst_snap>/ms_profiles/`.
pub fn copy_sidecar_to_snapshot(
    root: &Path,
    src_snap: Option<(&Path, &str)>,
    src_vdf: &Path,
    dst_snap: &Path,
    dst_folder_id: &str,
    dst_vdf: &Path,
) -> Result<bool, String> {
    let src_path = if let Some((snap_dir, orig_folder_id)) = src_snap {
        let Some(file_name) = src_vdf.file_name() else {
            return Ok(false);
        };
        let virtual_orig = Path::new(orig_folder_id).join(file_name);
        let src_key = vdf_profile_key(&virtual_orig);
        snap_dir.join("ms_profiles").join(format!("{src_key}.json"))
    } else {
        let src_key = vdf_profile_key(src_vdf);
        profiles_dir(root).join(format!("{src_key}.json"))
    };
    if !src_path.is_file() {
        return Ok(false);
    }
    let Some(dst_name) = dst_vdf.file_name() else {
        return Ok(false);
    };
    let virtual_dst = Path::new(dst_folder_id).join(dst_name);
    let dst_key = vdf_profile_key(&virtual_dst);
    let dst_dir = dst_snap.join("ms_profiles");
    fs::create_dir_all(&dst_dir).map_err(|e| e.to_string())?;
    fs::copy(&src_path, dst_dir.join(format!("{dst_key}.json"))).map_err(|e| e.to_string())?;
    Ok(true)
}

// ── Zero-Latency Runtime Action-Set & Layer Switch Tracker ────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerEdge {
    Press,
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetAction {
    ChangePreset(String),
    AddLayer(String),
    RemoveLayer(String),
    HoldLayer(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetSwitchRule {
    pub from_set_id: String,
    pub btn_bit: u32,
    pub edge: TriggerEdge,
    pub action: SetAction,
}

/// Extended button mask covering face/shoulder/trigger/stick/dpad/menu inputs from DS4-normalized frame.
pub fn extended_buttons_mask(ds4: &[u8; 64]) -> u32 {
    let mut m = u32::from(super::physical_buttons_mask(ds4));
    let sh = ds4[6];
    let hat = ds4[5] & 0x0F;
    if (sh & 0x20) != 0 {
        m |= 1 << 12; // Options / Start / Menu
    }
    if matches!(hat, 0 | 1 | 7) {
        m |= 1 << 13; // DPad Up
    }
    if matches!(hat, 3 | 4 | 5) {
        m |= 1 << 14; // DPad Down
    }
    if matches!(hat, 5 | 6 | 7) {
        m |= 1 << 15; // DPad Left
    }
    if matches!(hat, 1 | 2 | 3) {
        m |= 1 << 16; // DPad Right
    }
    m
}

fn source_to_btn_bit(source: &str) -> Option<u32> {
    let bit = match source {
        "右扳机" | "右扳机轻按" | "右扳机全按" | "right_trigger" => 0,
        "左扳机" | "左扳机轻按" | "左扳机全按" | "left_trigger" => 1,
        "右肩键" | "right_bumper" => 2,
        "左肩键" | "left_bumper" => 3,
        "下方键" | "button_a" => 4,
        "右方键" | "button_b" => 5,
        "左方键" | "button_x" => 6,
        "上方键" | "button_y" => 7,
        "左摇杆按下" | "left_stick_click" => 8,
        "右摇杆按下" | "right_stick_click" => 9,
        "中触控板" | "左触控板" | "右触控板" | "触控板按下" => 10,
        "返回" | "select" => 11,
        "菜单" | "start" => 12,
        "方向上" | "十字键上" | "dpad_north" => 13,
        "方向下" | "十字键下" | "dpad_south" => 14,
        "方向左" | "十字键左" | "dpad_west" => 15,
        "方向右" | "十字键右" | "dpad_east" => 16,
        _ => return None,
    };
    Some(1u32 << bit)
}

fn parse_set_action(cmd: &str) -> Option<SetAction> {
    let mut parts = cmd.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("controller_action") {
        return None;
    }
    let verb = parts.next()?;
    let target_1based: u32 = parts.next()?.parse().ok()?;
    let target_id = target_1based.checked_sub(1)?.to_string();
    if verb.eq_ignore_ascii_case("CHANGE_PRESET") {
        Some(SetAction::ChangePreset(target_id))
    } else if verb.eq_ignore_ascii_case("add_layer") {
        Some(SetAction::AddLayer(target_id))
    } else if verb.eq_ignore_ascii_case("remove_layer") {
        Some(SetAction::RemoveLayer(target_id))
    } else if verb.eq_ignore_ascii_case("hold_layer") {
        Some(SetAction::HoldLayer(target_id))
    } else {
        None
    }
}

/// Extract runtime action-set & layer switch rules from a parsed Steam VDF `Profile`.
pub fn extract_switch_rules(profile: &Profile) -> Vec<SetSwitchRule> {
    let mut rules = Vec::new();
    for (set_idx, set) in profile.sets.iter().enumerate() {
        for (row_idx, row) in set.rows.iter().enumerate() {
            let Some(btn_bit) = source_to_btn_bit(&row.source) else {
                continue;
            };
            let (raw_cmd, _) = profile.command_label(set_idx, row_idx);
            let Some(action) = parse_set_action(&raw_cmd) else {
                continue;
            };
            let edge = if row.trigger.contains("松开") || row.trigger.eq_ignore_ascii_case("Release") {
                TriggerEdge::Release
            } else {
                TriggerEdge::Press
            };
            rules.push(SetSwitchRule {
                from_set_id: set.id.clone(),
                btn_bit,
                edge,
                action,
            });
        }
    }
    rules
}

#[derive(Clone, Debug, Default)]
pub struct RuntimeSetTracker {
    pub base_set_id: String,
    pub active_layers: Vec<String>,
    pub prev_mask: u32,
}

impl RuntimeSetTracker {
    pub fn reset(&mut self, initial_set_id: &str) {
        self.base_set_id = if initial_set_id.is_empty() {
            "0".into()
        } else {
            initial_set_id.to_owned()
        };
        self.active_layers.clear();
        self.prev_mask = 0;
    }

    pub fn active_set_id(&self) -> &str {
        self.active_layers
            .last()
            .map(String::as_str)
            .unwrap_or(if self.base_set_id.is_empty() {
                "0"
            } else {
                &self.base_set_id
            })
    }

    /// Update active set / layer stack on button rising & falling edges. Returns `true` if changed.
    pub fn update(&mut self, mask: u32, rules: &[SetSwitchRule]) -> bool {
        if self.base_set_id.is_empty() {
            self.base_set_id = "0".into();
        }
        let rising = mask & !self.prev_mask;
        let falling = self.prev_mask & !mask;
        self.prev_mask = mask;
        if rising == 0 && falling == 0 {
            return false;
        }
        let before_base = self.base_set_id.clone();
        let before_layers = self.active_layers.clone();

        // Release any held layers whose button was released
        if falling != 0 {
            for r in rules {
                if let SetAction::HoldLayer(ref lid) = r.action
                    && (falling & r.btn_bit) != 0
                {
                    self.active_layers.retain(|x| x != lid);
                }
            }
        }

        // Evaluate rules active for the current base set or top active layer
        let cur_base = self.base_set_id.clone();
        let cur_layers = self.active_layers.clone();
        for r in rules {
            let in_scope = r.from_set_id == cur_base || cur_layers.iter().any(|l| l == &r.from_set_id);
            if !in_scope {
                continue;
            }
            let triggered = match r.edge {
                TriggerEdge::Press => (rising & r.btn_bit) != 0,
                TriggerEdge::Release => (falling & r.btn_bit) != 0,
            };
            if !triggered {
                continue;
            }
            match &r.action {
                SetAction::ChangePreset(target) => {
                    self.base_set_id = target.clone();
                    self.active_layers.clear();
                    break;
                }
                SetAction::AddLayer(lid) | SetAction::HoldLayer(lid) => {
                    if !self.active_layers.iter().any(|x| x == lid) {
                        self.active_layers.push(lid.clone());
                    }
                }
                SetAction::RemoveLayer(lid) => {
                    self.active_layers.retain(|x| x != lid);
                }
            }
        }

        self.base_set_id != before_base || self.active_layers != before_layers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf_sidecar_isolates_games_supports_action_sets_and_roundtrips_backups() {
        let root = std::env::temp_dir().join(format!(
            "ms-sidecar-test-{}-{}",
            std::process::id(),
            crate::version()
        ));
        let snap = root.join("Backups/snap1");
        fs::create_dir_all(&snap).unwrap();

        let vdf_a = Path::new("C:/Steam/config/sisr studio/delta.vdf");
        let vdf_b = Path::new("C:/Steam/config/730/delta.vdf");
        let vdf_copy = Path::new("C:/Steam/Exports/delta-Rust-1.vdf");
        let key_a = vdf_profile_key(vdf_a);
        let key_b = vdf_profile_key(vdf_b);
        assert_ne!(key_a, key_b, "same filename in different folders must not collide");

        let mut prof_a = VdfMsProfile::default();
        prof_a.default.sensitivity = 2.25;
        let mut ads_cfg = MsGyroConfig::default();
        ads_cfg.sensitivity = 0.85;
        ads_cfg.one_euro_cutoff = 4.0;
        prof_a.sets.insert("1".into(), ads_cfg.clone());

        save_sidecar_at(&root, &key_a, &prof_a).unwrap();
        let loaded = load_sidecar_at(&root, &key_a).unwrap();
        assert!((loaded.resolve("0").sensitivity - 2.25).abs() < 1e-4);
        assert!((loaded.resolve("1").sensitivity - 0.85).abs() < 1e-4);
        assert!((loaded.resolve("2").sensitivity - 2.25).abs() < 1e-4);
        assert!(loaded.has_set_override("1"));
        assert!(!loaded.has_set_override("0"));

        // Copy sidecar for Save-As / Duplicate
        assert!(copy_sidecar_at(&root, vdf_a, vdf_copy).unwrap());
        let copied = load_sidecar_at(&root, &vdf_profile_key(vdf_copy)).unwrap();
        assert!((copied.resolve("1").sensitivity - 0.85).abs() < 1e-4);

        // Snapshot backup + overwrite + restore
        assert_eq!(backup_sidecars_to_snapshot(&root, &snap).unwrap(), 2);
        let mut mutated = VdfMsProfile::default();
        mutated.default.sensitivity = 4.5;
        save_sidecar_at(&root, &key_a, &mutated).unwrap();
        assert!((load_sidecar_at(&root, &key_a).unwrap().resolve("1").sensitivity - 4.5).abs() < 1e-4);

        let staged = snapshot_sidecar(&snap, vdf_a).unwrap().unwrap();
        save_sidecar_at(&root, &key_a, &staged).unwrap();
        let restored = load_sidecar_at(&root, &key_a).unwrap();
        assert!((restored.resolve("0").sensitivity - 2.25).abs() < 1e-4);
        assert!((restored.resolve("1").sensitivity - 0.85).abs() < 1e-4);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn runtime_set_tracker_switches_on_ads_hold_and_layer_hold() {
        let l2 = 1u32 << 1;
        let r1 = 1u32 << 2;
        let rules = vec![
            SetSwitchRule {
                from_set_id: "0".into(),
                btn_bit: l2,
                edge: TriggerEdge::Press,
                action: SetAction::ChangePreset("1".into()),
            },
            SetSwitchRule {
                from_set_id: "1".into(),
                btn_bit: l2,
                edge: TriggerEdge::Release,
                action: SetAction::ChangePreset("0".into()),
            },
            SetSwitchRule {
                from_set_id: "0".into(),
                btn_bit: r1,
                edge: TriggerEdge::Press,
                action: SetAction::HoldLayer("2".into()),
            },
        ];

        let mut tracker = RuntimeSetTracker::default();
        tracker.reset("0");
        assert_eq!(tracker.active_set_id(), "0");

        // Hold L2 -> switches to ADS set "1"
        assert!(tracker.update(l2, &rules));
        assert_eq!(tracker.active_set_id(), "1");
        // Keep holding L2 -> stays in "1"
        assert!(!tracker.update(l2, &rules));
        // Release L2 -> returns to default set "0"
        assert!(tracker.update(0, &rules));
        assert_eq!(tracker.active_set_id(), "0");

        // Hold R1 -> pushes layer "2"; release R1 -> pops back to "0"
        assert!(tracker.update(r1, &rules));
        assert_eq!(tracker.active_set_id(), "2");
        assert!(tracker.update(0, &rules));
        assert_eq!(tracker.active_set_id(), "0");
    }
}
