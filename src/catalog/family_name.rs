// Inventory already rejects empty, invalid and linked files. The original
// filename and controller type never restrict which controller may use it.
pub fn visible_for_mode(path: &std::path::Path, _mode: i32) -> bool {
    !super::is_internal_layout(path)
        && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vdf"))
        && path.file_stem().is_some_and(|stem| !stem.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_offers_every_vdf_independent_of_output_selection() {
        use std::path::Path;
        for mode in -1..=4 {
            for name in [
                "训练-PS4.VDF", "controller_ps4.vdf", "训练__PS4.vdf", "自动保存.vdf",
                "训练__NS__PS.vdf", "训练__xBoX.vdf", "训练__PS.vdf", "训练__NS.VDF",
            ] {
                assert!(visible_for_mode(Path::new(name), mode), "{mode} {name}");
            }
            for name in [
                "训练__PS.vdf.bak",
                "note.txt",
                "布局",
                ".vdf",
                "_studio_physical.vdf",
                "_STUDIO_PHYSICAL.VDF",
            ] {
                assert!(!visible_for_mode(Path::new(name), mode));
            }
        }
    }

}
