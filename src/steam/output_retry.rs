//! Recheck the same layout while Steam finishes enumerating an output.
//! A retry is owned by Sync, so canceling a write (including Save to file)
//! always cancels its delayed submits, even for the same path and revision.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Route {
    game: bool,
    model: i32,
    account: u32,
    relay: u64,
}

impl Route {
    fn current(u: &Studio) -> Self {
        Self {
            game: u.get_game_mode(),
            model: crate::ps::active(u.get_mode()),
            account: catalog::input_account(),
            relay: crate::hid::mapped::source_generation(),
        }
    }
}

pub(super) struct OutputRetry {
    selection: (u32, PathBuf, u64),
    route: Route,
    due: Instant,
    last: Instant,
}

impl OutputRetry {
    fn new(selection: (u32, PathBuf, u64), route: Route, now: Instant) -> Self {
        Self {
            selection,
            route,
            due: now + Duration::from_millis(900),
            last: now + Duration::from_millis(2200),
        }
    }

    fn matches(&self, path: Option<&Path>, version: u64, app: Option<u32>, route: Route) -> bool {
        path == Some(self.selection.1.as_path())
            && version == self.selection.2
            && app == Some(self.selection.0)
            && route == self.route
    }

    fn due(&self, now: Instant) -> bool {
        now >= self.due
    }

    fn expired(&self, now: Instant) -> bool {
        // A modal dialog or a suspended PC must not trigger a late write.
        now.saturating_duration_since(self.last) >= Duration::from_millis(900)
    }
}

impl Sync {
    pub(crate) fn select_output(&mut self, u: &Studio, ed: &crate::Editor) {
        self.output_retry = None;
        self.select(u, ed, false);
        if let Some(selection) = &self.pending
            && !self.editing_in_steam()
            && !u.get_paused()
            && selection.2 == ed.version
            && ed.path.as_ref() == Some(&selection.1)
        {
            self.output_retry = Some(OutputRetry::new(
                selection.clone(),
                Route::current(u),
                Instant::now(),
            ));
        }
    }

    pub(super) fn output_retry_due(&self, now: Instant) -> bool {
        self.output_retry.as_ref().is_some_and(|job| job.due(now))
    }

    pub(super) fn retry_output(&mut self, u: &Studio, ed: &crate::Editor) {
        let now = Instant::now();
        let Some(mut job) = self.output_retry.take_if(|r| r.due(now)) else {
            return;
        };
        let game = u.get_game_mode();
        if job.expired(now)
            || ed.sync_blocked
            || u.get_stopping()
            || u.get_paused()
            || u.get_modal()
            || u.get_timeline()
            || u.get_dirty()
            || u.get_block_sync()
            || ed.profile.text != ed.base
            || self.editing_in_steam()
            || self.deferred_save.is_some()
            || !job.matches(ed.path.as_deref(), ed.version, app(game), Route::current(u))
            || (game && u.get_layout_game_id() != job.selection.0 as i32)
        {
            return;
        }

        // The normal sync path already handles in-flight writes and a pad
        // that isn't ready. Don't cancel its work or restart its timeout.
        if self.task.is_none() && self.pending.is_none() && self.switching.is_none() {
            self.send(u, &job.selection.1, job.selection.2);
            if self.pending.as_ref() != Some(&job.selection) {
                self.cancel();
                return;
            }
        }
        if now < job.last {
            job.due = job.last;
            self.output_retry = Some(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(now: Instant) -> OutputRetry {
        OutputRetry::new(
            (74, PathBuf::from("global/active.vdf"), 91),
            Route {
                game: false,
                model: 0,
                account: 89,
                relay: 18,
            },
            now,
        )
    }

    #[test]
    fn switching_output_never_submits_a_different_document_or_device() {
        let job = example(Instant::now());
        let p = Some(job.selection.1.as_path());
        let r = job.route;
        assert!(job.matches(p, 91, Some(74), r));
        assert!(!job.matches(None, 91, Some(74), r));
        assert!(!job.matches(Some(Path::new("other.vdf")), 91, Some(74), r));
        assert!(!job.matches(p, 92, Some(74), r));
        assert!(!job.matches(p, 91, None, r));
        assert!(!job.matches(p, 91, Some(29), r));
        for other in [
            Route { game: true, ..r },
            Route { model: 3, ..r },
            Route { account: 88, ..r },
            Route { relay: 19, ..r },
        ] {
            assert!(!job.matches(p, 91, Some(74), other));
        }
    }

    #[test]
    fn saving_locally_cancels_both_retries_even_without_a_revision_change() {
        let now = Instant::now();
        let ms = |n| now + Duration::from_millis(n);
        let mut sync = Sync {
            output_retry: Some(example(now)),
            ..Sync::default()
        };
        assert!(!sync.output_retry_due(ms(899)));
        assert!(sync.output_retry_due(ms(900)));
        assert!(!sync.output_retry.as_ref().unwrap().expired(ms(2200)));
        assert!(sync.output_retry.as_ref().unwrap().expired(ms(3100)));
        sync.cancel();
        assert!(!sync.output_retry_due(ms(900)));
        assert!(!sync.output_retry_due(ms(2200)));
    }
}
