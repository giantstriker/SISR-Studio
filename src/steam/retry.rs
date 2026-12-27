//! A failing import must not consume the observed signature. Each new
//! revision gets an immediate attempt; a locked file backs off to 30 seconds.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Backoff {
    failed: Option<(String, u8, Instant)>,
}
impl Backoff {
    pub fn run<T>(
        &mut self,
        sig: &str,
        now: Instant,
        operation: impl FnOnce() -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let failures = match &self.failed {
            Some((prev, count, due)) if prev == sig => {
                if now < *due {
                    return Ok(None);
                }
                *count
            }
            _ => 0,
        };
        match operation() {
            Ok(done) => {
                self.failed = None;
                Ok(Some(done))
            }
            Err(e) => {
                let delay = [2, 5, 15, 30][usize::from(failures.min(3))];
                self.failed = Some((
                    sig.into(),
                    failures.saturating_add(1),
                    now + Duration::from_secs(delay),
                ));
                if failures == 0 { Err(e) } else { Ok(None) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_same_signature_retries_after_cooldown_without_flooding() {
        let start = Instant::now();
        let mut b = Backoff::default();
        assert!(b.run::<bool>("a", start, || Err("locked".into())).is_err());
        assert_eq!(b.run::<bool>("a", start, || panic!()).unwrap(), None);
        assert_eq!(
            b.run("a", start + Duration::from_secs(2), || Ok(true))
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            b.run("a", start + Duration::from_secs(2), || Ok(false))
                .unwrap(),
            Some(false)
        );
        assert!(b.run::<bool>("a", start, || Err("locked".into())).is_err());
        assert_eq!(b.run("b", start, || Ok(true)).unwrap(), Some(true));
    }
}
