//! Process exit codes shared by the installer and the non-elevated helper.
//! Zero and ordinary application exit codes do not establish registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    Added = 40,
    Updated = 41,
    Present = 42,
    Artwork = 43,
    NoSteam = 44,
    NoAccount = 45,
    Busy = 46,
    Conflict = 47,
    Failed = 48,
    Unverified = 49,
    RecoveryRequired = 50,
}
impl From<i32> for Status {
    fn from(code: i32) -> Self {
        use Status::*;
        [
            Added,
            Updated,
            Present,
            Artwork,
            NoSteam,
            NoAccount,
            Busy,
            Conflict,
            Failed,
            Unverified,
            RecoveryRequired,
        ]
        .into_iter()
        .find(|s| *s as i32 == code)
        .unwrap_or(Failed)
    }
}
