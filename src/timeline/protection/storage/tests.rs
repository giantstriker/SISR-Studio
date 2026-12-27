use super::super::tests::sample;
use super::*;
use crate::Editor;

struct Sandbox {
    dir: PathBuf,
    store: PathBuf,
    path: PathBuf,
}
impl Sandbox {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "sisr-delay-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&dir).unwrap();
        Self {
            store: dir.join("Macros/Extended"),
            path: dir.join("练习.vdf"),
            dir,
        }
    }
    fn save(&self, start: u32, end: u32) -> (Editor, String) {
        let (raw, clipped, rules) = sample(start, end);
        fs::write(&self.path, &raw).unwrap();
        let mut g = Guard::default();
        g.rules = rules;
        g.persist_at(&self.store, &self.path, &raw).unwrap();
        let mut ed = Editor::load(&self.path).unwrap();
        ed.delays = Guard::from_dir(&self.store, &self.path);
        assert!(ed.delays.has_rules());
        (ed, clipped)
    }
    fn external(&self, ed: &Editor, raw: &str) -> Editor {
        fs::write(&self.path, raw).unwrap();
        let mut next = Editor::load(&self.path).unwrap();
        next.delays = Guard::from_dir(&self.store, &self.path);
        next.delays
            .carry_from(&ed.delays, ed.version, &ed.base, raw);
        next
    }
    fn repair(
        &self,
        ed: &mut Editor,
        active: &Path,
        recent: bool,
        now: Instant,
    ) -> Result<bool, String> {
        catalog::restore_delays_in(ed, active, recent, &self.dir.join("backup"), now, |p| {
            p.parent() == Some(self.dir.as_path())
        })
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
#[test]
fn record_requires_exact_publish_and_does_not_leak_across_folders() {
    let s = Sandbox::new();
    let (raw, cap, rules) = sample(3000, 20);
    let mut g = Guard::default();
    g.rules = rules;
    fs::write(&s.path, &cap).unwrap();
    assert!(g.persist_at(&s.store, &s.path, &raw).is_err());
    assert!(!s.store.exists());
    let (ed, _) = s.save(3000, 20);
    let other = s.dir.join("other/练习.vdf");
    let file = destination(&s.store, &s.path).unwrap().0;
    fs::copy(&file, destination(&s.store, &other).unwrap().0).unwrap();
    assert!(!Guard::from_dir(&s.store, &other).has_rules());
    assert!(!ed.delays.pending());
    fs::write(&file, b"{").unwrap();
    assert!(!Guard::from_dir(&s.store, &s.path).has_rules());
    fs::File::create(file)
        .unwrap()
        .set_len(MAX_FILE + 1)
        .unwrap();
    assert!(!Guard::from_dir(&s.store, &s.path).has_rules());
}
#[test]
fn repair_preserves_unrelated_edits_backs_up_and_never_loops() {
    let s = Sandbox::new();
    let (ed, clip) = s.save(3000, 5000);
    let change = |text: &str| text.replace("key_press ESCAPE", "key_press Z");
    let expected = change(&ed.base);
    let clip = change(&clip);
    let mut doc = s.external(&ed, &clip);
    assert!(doc.delays.pending());
    let start = doc.delays.pending.as_ref().unwrap().since;
    assert!(!s.repair(&mut doc, &s.path, false, start).unwrap());
    let now = start + Duration::from_secs(1);
    assert!(s.repair(&mut doc, &s.path, true, now).unwrap());
    assert_eq!(doc.base, expected);
    assert_eq!(doc.saved, expected);
    assert_eq!(fs::read_to_string(&s.path).unwrap(), expected);
    let backup = fs::read_dir(s.dir.join("backup"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read_to_string(backup.join("练习.vdf")).unwrap(), clip);
    assert!(!s.repair(&mut doc, &s.path, false, now).unwrap());
    let mut again = s.external(&doc, &clip);
    again.delays.pending.as_mut().unwrap().since = now;
    assert!(
        s.repair(&mut again, &s.path, true, now + Duration::from_secs(1))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&s.path).unwrap(), clip);
    let mut second = s.external(&doc, &clip);
    second.delays.pending.as_mut().unwrap().since = now + Duration::from_secs(6);
    assert!(
        s.repair(&mut second, &s.path, true, now + Duration::from_secs(7))
            .unwrap()
    );
    let third = s.external(&second, &clip);
    assert!(!third.delays.pending());
}
#[test]
fn ambiguous_manual_change_dirty_document_and_races_never_get_overwritten() {
    for condition in 0..6 {
        let s = Sandbox::new();
        let (ed, clip) = s.save(4000, 40);
        let mut doc = s.external(&ed, &clip);
        assert!(doc.delays.pending());
        let mut current = clip.clone();
        let mut active = s.path.clone();
        let mut elapsed = 1;
        match condition {
            0 => (), // single ambiguous edit on a named file
            1 => doc.profile.text.push(' '),
            2 => doc.sync_blocked = true,
            3 => active = s.dir.join("other.vdf"),
            4 => {
                current.push_str(" // new edit");
                fs::write(&s.path, &current).unwrap();
            }
            _ => elapsed = 16,
        }
        let now = Instant::now() + Duration::from_secs(elapsed);
        assert!(
            s.repair(&mut doc, &active, condition != 0, now).is_err(),
            "{condition}"
        );
        assert!(!doc.delays.pending());
        assert_eq!(fs::read_to_string(&s.path).unwrap(), current);
        assert_eq!(doc.base, clip);
    }
}
#[test]
fn verified_recent_apply_allows_one_field_and_disarm_survives_reload() {
    let s = Sandbox::new();
    let (ed, clip) = s.save(3000, 0);
    let mut doc = s.external(&ed, &clip);
    assert!(
        s.repair(
            &mut doc,
            &s.path,
            true,
            Instant::now() + Duration::from_secs(1)
        )
        .unwrap()
    );
    assert_eq!(doc.base, ed.base);
    doc.delays.rules = Rules::default();
    doc.delays.persist_at(&s.store, &s.path, &doc.base).unwrap();
    assert!(!Guard::from_dir(&s.store, &s.path).has_rules());
}
#[test]
fn autosave_is_pinned_and_never_modified_by_delay_repair() {
    for race in [false, true] {
        let s = Sandbox::new();
        let (mut ed, clip) = s.save(5100, 50);
        let peer = s.dir.join("00001234.vdf");
        let mut incoming = clip.replace("key_press ESCAPE", "key_press F9");
        fs::write(&peer, &incoming).unwrap();
        let stamp = fs::metadata(&s.path).unwrap().modified().unwrap() + Duration::from_millis(20);
        fs::File::options()
            .write(true)
            .open(&peer)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert!(
            catalog::adopt_autosave_in(&mut ed, &peer, 1, false, &s.dir.join("backup"), |_| true)
                .unwrap()
        );
        assert!(ed.delays.pending());
        let before = ed.base.clone();
        if race {
            incoming.push_str(" // racing edit");
            fs::write(&peer, &incoming).unwrap();
        }
        let result = s.repair(
            &mut ed,
            &peer,
            false,
            Instant::now() + Duration::from_secs(1),
        );
        if race {
            assert!(result.is_err());
            assert_eq!(ed.base, before);
        } else {
            assert!(result.unwrap());
            assert_eq!(ed.base, before.replace("\"1000\"", "\"5100\""));
        }
        assert_eq!(fs::read_to_string(&s.path).unwrap(), ed.base);
        assert!(ed.base.contains("key_press F9"));
        assert_eq!(fs::read_to_string(&peer).unwrap(), incoming);
    }
}

#[test]
fn two_clipped_fields_are_not_proof_and_a_competing_disarm_wins() {
    for case in 0..5 {
        let s = Sandbox::new();
        let (ed, clip) = s.save(4000, 2800);
        let mut draft = s.external(&ed, &clip);
        let file = destination(&s.store, &s.path).unwrap().0;
        let _held = match case {
            0 => None,
            1 => {
                fs::remove_file(&file).unwrap();
                None
            }
            2 => {
                fs::write(&file, b"{").unwrap();
                None
            }
            3 => {
                let mut other = Guard::from_dir(&s.store, &s.path);
                other.rules = Rules::default();
                other.persist_at(&s.store, &s.path, &clip).unwrap();
                None
            }
            _ => Some(acquire(&file).unwrap()),
        };
        assert!(
            s.repair(
                &mut draft,
                &s.path,
                case != 0,
                Instant::now() + Duration::from_secs(1)
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&s.path).unwrap(), clip);
        if case != 0 {
            draft.delays.rules = Rules::default();
            assert!(draft.delays.persist_at(&s.store, &s.path, &clip).is_err());
        }
    }
}
#[test]
fn fast_poll_first_on_the_open_autosave_preserves_rules_and_cooldown() {
    let s = Sandbox::new();
    let (mut ed, clip) = s.save(2000, 50);
    let before = ed.version;
    fs::write(&s.path, &clip).unwrap();
    let adopt = |e: &mut Editor| {
        catalog::adopt_autosave_in(e, &s.path, 1, false, &s.dir.join("backup"), |_| true)
    };
    ed.profile.text.push(' ');
    assert!(adopt(&mut ed).is_err());
    assert!(ed.profile.text.ends_with(' '));
    ed.profile.text.pop();
    assert!(adopt(&mut ed).unwrap());
    assert!(ed.delays.pending());
    assert_eq!(ed.delays.prior_version(), Some(before));
    assert!(!adopt(&mut ed).unwrap());
    let t = Instant::now() + Duration::from_secs(1);
    assert!(s.repair(&mut ed, &s.path, true, t).unwrap());
    fs::write(&s.path, &clip).unwrap();
    assert!(adopt(&mut ed).unwrap());
    ed.delays.pending.as_mut().unwrap().since = t;
    assert!(
        s.repair(&mut ed, &s.path, true, t + Duration::from_secs(2))
            .is_err()
    );
    assert_eq!(fs::read_to_string(&s.path).unwrap(), clip);
}

#[test]
fn same_file_poll_preserves_an_external_change_of_controller_type() {
    let s = Sandbox::new();
    let (mut ed, clip) = s.save(3100, 50);
    let new_type = clip.replace("controller_ps4", "controller_xbox360");
    assert_ne!(clip, new_type);
    fs::write(&s.path, &new_type).unwrap();
    let backup = s.dir.join("backup");
    assert!(catalog::adopt_autosave_in(&mut ed, &s.path, 1, false, &backup, |_| true).unwrap());
    assert_eq!(ed.profile.controller, "controller_xbox360");
    assert_eq!(ed.base, new_type);
    assert_eq!(fs::read_to_string(&s.path).unwrap(), new_type);
    assert!(!backup.exists());
    ed.delays.cancel();
    assert!(!ed.delays.pending());
    assert!(
        !s.repair(
            &mut ed,
            &s.path,
            true,
            Instant::now() + Duration::from_secs(2)
        )
        .unwrap()
    );
}

#[test]
fn undo_redo_move_the_vdf_and_the_rules_together_and_never_consume_bad_history() {
    let s = Sandbox::new();
    let (mut ed, clipped) = s.save(3400, 20);
    let original = ed.profile.text.clone();
    let rules = ed.delays.rules.clone();
    ed.history.push(crate::Revision {
        text: clipped.clone(),
        rules: Default::default(),
    });
    assert!(ed.restore_revision(false).unwrap());
    assert_eq!(ed.profile.text, clipped);
    assert!(!ed.delays.has_rules());
    assert!(ed.restore_revision(true).unwrap());
    assert_eq!(ed.profile.text, original);
    assert!(ed.delays.rules == rules);
    assert!(!ed.restore_revision(true).unwrap());
    for redo in [false, true] {
        let bad = crate::Revision {
            text: "invalid {".into(),
            rules: Default::default(),
        };
        if redo {
            ed.redo.push(bad);
        } else {
            ed.history.push(bad);
        }
        let before = (ed.history.len(), ed.redo.len(), ed.version);
        assert!(ed.restore_revision(redo).is_err());
        assert_eq!(before, (ed.history.len(), ed.redo.len(), ed.version));
        assert!(ed.delays.rules == rules);
        assert_eq!(ed.profile.text, original);
    }
    assert_eq!(fs::read_to_string(&s.path).unwrap(), original);
}
