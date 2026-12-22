//! A small KeyValues reader. Keep the original bytes and replace only edited tokens.
use std::ops::Range;

#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub key_start: usize,
    pub value: Option<String>,
    pub span: Range<usize>,
    pub children: Vec<Entry>,
}
impl Entry {
    pub fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Entry> {
        self.children
            .iter()
            .filter(move |n| n.name.eq_ignore_ascii_case(key))
    }
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.children
            .iter()
            .find(|n| n.name.eq_ignore_ascii_case(key))
    }
    pub fn text(&self, key: &str) -> &str {
        self.get(key).and_then(|n| n.value.as_deref()).unwrap_or("")
    }
}
struct Reader<'a> {
    s: &'a str,
    i: usize,
    desktop_escapes: bool,
}
impl Reader<'_> {
    fn at(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }
    fn skip(&mut self) {
        loop {
            while self.at().is_some_and(|b| b.is_ascii_whitespace()) {
                self.i += 1;
            }
            if !self.s[self.i..].starts_with("//") {
                break;
            }
            self.i += self.s[self.i..].find('\n').unwrap_or(self.s.len() - self.i);
        }
    }
    fn token(&mut self) -> Result<String, String> {
        let start = self.i;
        if self.at() != Some(b'"') {
            while self
                .at()
                .is_some_and(|b| !b.is_ascii_whitespace() && !b"{}\"".contains(&b))
            {
                self.i += 1
            }
            if start == self.i {
                return Err(format!("缺少字段，位置 {}", start));
            }
            return Ok(self.s[start..self.i].to_owned());
        }
        self.i += 1;
        let mut value = String::new();
        let mut chars = self.s[self.i..].chars();
        while let Some(ch) = chars.next() {
            self.i += ch.len_utf8();
            match ch {
                '"' => return Ok(value),
                '\\' => {
                    let Some(c) = chars.next() else { break };
                    self.i += c.len_utf8();
                    match c {
                        't' => value.push('\t'),
                        'r' => value.push('\r'),
                        'n' => value.push('\n'),
                        '\\' | '"' => value.push(c),
                        // The original desktop codec consumes the escape even for
                        // unrecognised sequences. Slint preserves the original slash.
                        _ if self.desktop_escapes => value.push(c),
                        _ => {
                            value.push('\\');
                            value.push(c)
                        }
                    }
                }
                _ => value.push(ch),
            }
        }
        Err(format!("引号未闭合，位置 {}", start))
    }
    fn section(&mut self, depth: u8) -> Result<Vec<Entry>, String> {
        if depth > 96 {
            return Err("嵌套过深".into());
        }
        let mut entries = vec![];
        loop {
            self.skip();
            match self.at() {
                None if depth == 0 => break,
                None => return Err("缺少右括号".into()),
                Some(b'}') if depth > 0 => {
                    self.i += 1;
                    break;
                }
                _ => {}
            }
            let key_start = self.i;
            let name = self.token()?;
            self.skip();
            let start = self.i;
            let (value, children) = if self.at() == Some(b'{') {
                self.i += 1;
                (None, self.section(depth + 1)?)
            } else {
                (Some(self.token()?), vec![])
            };
            entries.push(Entry {
                key_start,
                name,
                value,
                span: start..self.i,
                children,
            });
        }
        Ok(entries)
    }
}
pub fn read_all(s: &str) -> Result<Vec<Entry>, String> {
    read_tree(s, false)
}
pub fn read_tree(s: &str, desktop_escapes: bool) -> Result<Vec<Entry>, String> {
    let mut r = Reader {
        s,
        i: if s.starts_with('\u{feff}') { 3 } else { 0 },
        desktop_escapes,
    };
    r.section(0)
}
pub fn read(s: &str) -> Result<Entry, String> {
    read_all(s)?
        .into_iter()
        .find(|e| e.name.eq_ignore_ascii_case("controller_mappings") && e.value.is_none())
        .ok_or_else(|| "这不是 Steam 手柄布局".into())
}
pub fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
#[test]
fn repeated_and_unknown() {
    let src = "\u{feff}controller_mappings { // note\n key \"a\\\"b\" key \"中文\" extra { x 1 } }";
    let r = read(src).unwrap();
    assert_eq!(r.all("KEY").count(), 2);
    assert_eq!(r.text("key"), "a\"b");
    assert_eq!(&src[r.get("extra").unwrap().span.clone()], "{ x 1 }");
    assert!(read("controller_mappings { x \"missing").is_err());
}
