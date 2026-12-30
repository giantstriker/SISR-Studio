// Used by both Cargo's build script and the standalone setup program.
pub fn display(version: &str) -> String {
    match version.split_once('-') {
        None => version.to_owned(),
        Some((base, suffix)) => {
            let (channel, number) = suffix.split_once('.').unwrap_or((suffix, ""));
            let name = match channel {
                "alpha" => "Alpha",
                "beta" => "Beta",
                "rc" => "RC",
                other => other,
            };
            if number.is_empty() {
                format!("{base} {name}")
            } else {
                format!("{base} {name} {number}")
            }
        }
    }
}
