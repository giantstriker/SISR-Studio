//! Data-only translations. Source placeholders are numbered in the order in
//! which they appear. A translation may reorder them, never omit an argument.
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Read,
    path::Path,
};

pub(super) const ENGLISH: &str = include_str!("en-US.json");
const LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema: u32,
    id: String,
    name: String,
    fallback: Option<String>,
    strings: BTreeMap<String, String>,
}

pub(super) struct Pack {
    pub id: String,
    pub name: String,
    pub english_fallback: bool,
    words: HashMap<String, String>,
    patterns: Vec<Pattern>,
}

struct Pattern {
    parts: Vec<String>,
    output: String,
    weight: usize,
}

fn valid_id(s: &str) -> bool {
    let mut segments = s.split('-');
    let lang = segments.next().unwrap_or_default();
    (2..=8).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_alphabetic())
        && s.len() <= 40
        && segments
            .all(|s| (1..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        && !s.eq_ignore_ascii_case("system")
}

fn tokens(s: &str) -> Option<Vec<usize>> {
    let mut count = Vec::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let n = chars.next()?.to_digit(10)? as usize;
                if chars.next()? != '}' || n >= 8 {
                    return None;
                }
                count.push(n);
            }
            '}' => return None,
            _ => {}
        }
    }
    Some(count)
}

impl Pattern {
    fn new(key: &str, output: String) -> Option<Self> {
        let fields = tokens(key)?;
        let mut translated = tokens(&output)?;
        translated.sort_unstable();
        if fields.is_empty() || fields != translated || !fields.iter().copied().eq(0..fields.len())
        {
            return None;
        }
        let mut parts = Vec::new();
        let mut rest = key;
        for i in fields {
            let (p, s) = rest.split_once(&format!("{{{i}}}"))?;
            if i > 0 && p.is_empty() {
                return None;
            }
            parts.push(p.to_owned());
            rest = s;
        }
        parts.push(rest.to_owned());
        let weight = parts.iter().map(String::len).sum::<usize>();
        if weight < 2 || !key.chars().any(|c| c.is_alphabetic()) {
            return None;
        }
        Some(Self {
            parts,
            output,
            weight,
        })
    }

    // Match literal delimiters in order, with no regular expression or backtracking.
    fn apply(&self, s: &str, mut arg: impl FnMut(&str) -> String) -> Option<String> {
        let mut rest = s.strip_prefix(&self.parts[0])?;
        let mut args = [""; 8];
        let end = self.parts.len() - 1;
        for i in 1..end {
            let (head, tail) = rest.split_once(&self.parts[i])?;
            args[i - 1] = head;
            rest = tail;
        }
        args[end - 1] = rest.strip_suffix(&self.parts[end])?;
        let mut result = String::with_capacity(s.len() + self.output.len());
        let mut tail = self.output.as_str();
        while let Some((literal, next)) = tail.split_once('{') {
            result.push_str(literal);
            let i = (next.as_bytes()[0] - b'0') as usize;
            result.push_str(&arg(args[i]));
            tail = &next[2..];
        }
        result.push_str(tail);
        Some(result)
    }
}

impl Pack {
    pub fn parse(raw: &str, reference: Option<&Self>) -> Option<Self> {
        let file: File = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
        if file.schema != 1
            || !valid_id(&file.id)
            || file.name.trim().is_empty()
            || file.name.chars().count() > 48
            || file.name.chars().any(char::is_control)
            || file.strings.len() > 12000
            || file.strings.is_empty()
            || !matches!(file.fallback.as_deref(), None | Some("en-US" | "zh-CN"))
        {
            return None;
        }
        let mut words = HashMap::new();
        let mut patterns = Vec::new();
        for (key, value) in file.strings {
            if key.is_empty()
                || key.len() > 2048
                || value.trim().is_empty()
                || value.len() > 4096
                || value
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
            {
                return None;
            }
            if reference.is_some_and(|e| !e.words.contains_key(&key)) {
                continue;
            }
            if key.contains(['{', '}']) || value.contains(['{', '}']) {
                patterns.push(Pattern::new(&key, value.clone())?);
            }
            words.insert(key, value);
        }
        if words.is_empty() {
            return None;
        }
        patterns.sort_by_key(|p| std::cmp::Reverse(p.weight));
        Some(Self {
            id: file.id,
            name: file.name.trim().to_owned(),
            english_fallback: file.fallback.as_deref() != Some("zh-CN"),
            words,
            patterns,
        })
    }

    pub fn read(path: &Path, reference: &Self) -> Option<Self> {
        let meta = fs::symlink_metadata(path).ok()?;
        use std::os::windows::fs::MetadataExt;
        if !meta.is_file() || meta.len() > LIMIT || meta.file_attributes() & 0x400 != 0 {
            return None;
        }
        let mut text = String::new();
        fs::File::open(path)
            .ok()?
            .take(LIMIT + 1)
            .read_to_string(&mut text)
            .ok()?;
        if text.len() as u64 > LIMIT {
            return None;
        }
        Self::parse(&text, Some(reference))
    }

    pub fn lookup(&self, s: &str, arg: impl Fn(&str) -> String) -> Option<String> {
        if let Some(found) = self.words.get(s) {
            return Some(found.clone());
        }
        self.patterns.iter().find_map(|p| p.apply(s, &arg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbered_fields_are_opaque_and_reorderable() {
        let p = Pattern::new("共 {0} 个 · {1}".into(), "{1} ({0})".into()).unwrap();
        assert_eq!(
            p.apply("共 2 个 · {0}.vdf", str::to_owned).unwrap(),
            "{0}.vdf (2)"
        );
        assert!(p.apply("其他 2 个 · 我的游戏", str::to_owned).is_none());
        for broken in [
            "No count",
            "{0}{0}",
            "{1}",
            "{5}",
            "{0} {2}",
            "{0}{1}}",
            "{0}{1}{2}",
        ] {
            assert!(Pattern::new("共 {0} 个 · {1}", broken.into()).is_none());
        }
    }
    #[test]
    fn malformed_and_unsafe_packages_are_not_used() {
        for bad in [
            "bad",
            r#"{"schema":1}"#,
            r#"{"schema":2,"id":"fr","name":"French","strings":{"中文":"Chinese"}}"#,
            r#"{"schema":1,"id":"../ru","name":"RU","strings":{"示例":"Ex"}}"#,
            r#"{"schema":1,"id":"ru","name":"RU","strings":{"总计 {0}":"{1}"}}"#,
            r#"{"schema":1,"id":"xx","name":"XX","strings":{"确定":"\u0000"}}"#,
        ] {
            assert!(Pack::parse(bad, None).is_none());
        }
    }
}
