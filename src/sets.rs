use crate::{
    profile::Profile,
    vdf::{self, Entry, quote},
};
fn put(text: &str, section: &Entry, key: &str, value: &str) -> Result<Profile, String> {
    let mut out = text.to_owned();
    if let Some(e) = section.get(key) {
        if e.value.is_none() {
            return Err("目标字段格式不兼容".into());
        }
        out.replace_range(e.span.clone(), &quote(value))
    } else if section.value.is_none() {
        out.insert_str(
            section.span.end - 1,
            &format!("\n{} {}\n", quote(key), quote(value)),
        )
    } else {
        return Err("无法写入此节点".into());
    }
    Profile::parse(out)
}
const CURSOR: [&str; 2] = [
    "action_set_trigger_cursor_show",
    "action_set_trigger_cursor_hide",
];
impl Profile {
    pub fn cursor(&self) -> [i32; 2] {
        let Ok(root) = vdf::read(&self.text) else {
            return [0, 0];
        };
        CURSOR.map(|key| {
            root.get("settings")
                .and_then(|s| s.text(key).parse::<u32>().ok())
                .and_then(|id| id.checked_sub(1))
                .and_then(|id| self.sets.iter().position(|s| s.id == id.to_string()))
                .map_or(0, |i| i as i32 + 1)
        })
    }
    pub fn set_cursor(&self, kind: usize, index: usize) -> Result<Self, String> {
        let key = CURSOR.get(kind).ok_or("光标状态错误")?;
        let value = if index == 0 {
            0
        } else {
            self.sets
                .get(index - 1)
                .and_then(|s| s.id.parse::<u32>().ok())
                .and_then(|n| n.checked_add(1))
                .ok_or("无效的操作集")?
        }
        .to_string();
        let root = vdf::read(&self.text)?;
        if let Some(s) = root.get("settings") {
            put(&self.text, s, key, &value)
        } else {
            let mut out = self.text.clone();
            out.insert_str(
                root.span.end - 1,
                &format!("\n\"settings\" {{ \"{key}\" \"{value}\" }}\n"),
            );
            Self::parse(out)
        }
    }
    pub fn manage_set(&self, idx: usize, op: i32, title: &str) -> Result<Self, String> {
        let title = title.trim();
        if op < 2
            && (title.is_empty()
                || title.len() > 160
                || title.contains(['\n', '\r', '\0'])
                || title.starts_with('#')
                || self
                    .sets
                    .iter()
                    .any(|s| s.title.eq_ignore_ascii_case(title)))
        {
            return Err("请使用未重复的操作集名称".into());
        }
        let root = vdf::read(&self.text)?;
        let set = self.sets.get(idx).ok_or("操作集无效")?;
        let p = root
            .all("preset")
            .find(|p| p.text("id") == set.id)
            .ok_or("操作集不存在")?;
        let name = p.text("name");
        if root.get("actions").is_none() {
            let mut s = self.text.clone();
            s.insert_str(root.span.end - 1, "\n\"actions\" {}\n");
            return Profile::parse(s)?.manage_set(idx, op, title);
        }
        let actions = root
            .get("actions")
            .filter(|a| a.value.is_none())
            .ok_or("缺少操作集元数据")?;
        let mut text = self.text.clone();
        if op == 0 {
            if let Some(node) = actions.get(name) {
                return put(&text, node, "title", title);
            }
            text.insert_str(
                actions.span.end - 1,
                &format!(
                    "\n{} {{ \"title\" {} \"legacy_set\" \"1\" }}\n",
                    quote(name),
                    quote(title)
                ),
            );
        } else if op == 1 {
            let next = |k: &str| {
                root.children
                    .iter()
                    .filter(|e| e.name.eq_ignore_ascii_case(k))
                    .filter_map(|a| a.text("id").parse::<u32>().ok())
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or("编号溢出")
            };
            let id = next("preset")?;
            let key = format!("StudioSet{id}");
            if actions.get(&key).is_some() {
                return Err("操作集名称冲突".into());
            }
            let mut gid = next("group")?;
            let mut groups = String::new();
            let mut links = String::new();
            for link in &p.get("group_source_bindings").ok_or("缺少输入组")?.children {
                let g = root
                    .all("group")
                    .find(|g| g.text("id") == link.name)
                    .ok_or("输入组不存在")?;
                let mut copy = text[g.span.clone()].to_owned();
                let s = g.get("id").ok_or("输入组编号无效")?.span.clone();
                copy.replace_range(
                    s.start - g.span.start..s.end - g.span.start,
                    &quote(&gid.to_string()),
                );
                groups.push_str(&format!("\n\"group\" {copy}\n"));
                links.push_str(&format!(
                    "\"{gid}\" {} ",
                    quote(link.value.as_ref().ok_or("无效绑定")?)
                ));
                gid = gid.checked_add(1).ok_or("编号溢出")?;
            }
            text.insert_str(root.span.end-1,&format!("{groups}\n\"preset\" {{ \"id\" \"{id}\" \"name\" \"{key}\" \"group_source_bindings\" {{ {links} }} }}\n"));
            text.insert_str(
                actions.span.end - 1,
                &format!(
                    "\n\"{key}\" {{ \"title\" {} \"legacy_set\" \"1\" }}\n",
                    quote(title)
                ),
            );
        } else if op == 2 {
            if idx == 0
                || idx + 1 != self.sets.len()
                || root.all("preset").count() != self.sets.len()
            {
                return Err("仅允许移除不含操作集层的末尾非默认操作集".into());
            }
            let n = set
                .id
                .parse::<u32>()
                .ok()
                .and_then(|n| n.checked_add(1))
                .ok_or("编号错误")?;
            if self.cursor().contains(&(idx as i32 + 1))
                || text
                    .to_ascii_uppercase()
                    .contains(&format!("CHANGE_PRESET {n} "))
            {
                return Err("请先移除指向这个操作集的切换".into());
            }
            let mut spans = vec![p.key_start..p.span.end];
            if let Some(a) = actions.get(name) {
                spans.push(a.key_start..a.span.end)
            }
            if let Some(links) = p.get("group_source_bindings") {
                for l in &links.children {
                    if !root.all("preset").any(|o| {
                        o.text("id") != set.id
                            && o.get("group_source_bindings")
                                .is_some_and(|s| s.get(&l.name).is_some())
                    }) {
                        if let Some(g) = root.all("group").find(|g| g.text("id") == l.name) {
                            spans.push(g.key_start..g.span.end)
                        }
                    }
                }
            }
            spans.sort_by_key(|s| s.start);
            spans.dedup();
            for span in spans.into_iter().rev() {
                text.replace_range(span, "")
            }
        } else {
            return Err("不支持此操作".into());
        }
        Self::parse(text)
    }
}
#[test]
fn independent() {
    let p = Profile::parse(include_str!("../examples/demo.vdf").into())
        .unwrap()
        .manage_set(0, 1, "副本")
        .unwrap();
    let p = p
        .replace(2, 0, "key_press W")
        .unwrap()
        .manage_set(2, 0, "新名字")
        .unwrap();
    assert_ne!(p.sets[0].rows[0].output, p.sets[2].rows[0].output);
    assert_eq!(p.sets[2].title, "新名字");
    let p = p.set_cursor(0, 3).unwrap();
    assert_eq!(p.cursor(), [3, 0]);
    assert!(p.manage_set(2, 2, "").is_err());
    assert_eq!(
        p.set_cursor(0, 0)
            .unwrap()
            .manage_set(2, 2, "")
            .unwrap()
            .sets
            .len(),
        2
    );
}
const GYRO: [&str; 4] = [
    "",
    "gyro_to_mouse",
    "gyro_to_joystick",
    "gyro_to_camera_angles",
];
impl Profile {
    pub fn gyro(&self, idx: usize) -> i32 {
        let Ok(tree) = vdf::read(&self.text) else {
            return 0;
        };
        let Some(link) = tree
            .all("preset")
            .find(|p| p.text("id") == self.sets[idx].id)
            .and_then(|p| p.get("group_source_bindings"))
            .and_then(|l| {
                l.children
                    .iter()
                    .find(|c| c.value.as_deref() == Some("gyro active"))
            })
        else {
            return 0;
        };
        let mode = tree
            .all("group")
            .find(|g| g.text("id") == link.name)
            .map(|g| g.text("mode"))
            .unwrap_or("");
        GYRO.iter().position(|m| *m == mode).map_or(4, |i| i as i32)
    }
    pub fn select_gyro(&self, idx: usize, mode: usize) -> Result<Self, String> {
        let target = GYRO.get(mode).ok_or("特殊模式保留原值")?;
        let tree = vdf::read(&self.text)?;
        let links = tree
            .all("preset")
            .find(|p| p.text("id") == self.sets[idx].id)
            .and_then(|p| p.get("group_source_bindings"))
            .filter(|l| l.value.is_none())
            .ok_or("无输入组")?;
        let mut out = self.text.clone();
        let selected = links.children.iter().find(|l| {
            matches!(l.value.as_deref(), Some("gyro active" | "gyro inactive"))
                && tree
                    .all("group")
                    .any(|g| g.text("id") == l.name && g.text("mode") == *target)
        });
        if mode != 0 && selected.is_none() {
            let id = tree
                .all("group")
                .filter_map(|g| g.text("id").parse::<u32>().ok())
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or("编号溢出")?;
            out.insert_str(tree.span.end-1,&format!("\n\"group\" {{ \"id\" \"{id}\" \"mode\" \"{target}\" \"inputs\" {{}} \"settings\" {{}} }}\n"));
            out.insert_str(links.span.end - 1, &format!(" \"{id}\" \"gyro active\" "));
        }
        for l in links.children.iter().rev() {
            if mode != 0 && selected.is_some_and(|s| s.name == l.name) {
                out.replace_range(l.span.clone(), "\"gyro active\"")
            } else if l.value.as_deref() == Some("gyro active") {
                out.replace_range(l.span.clone(), "\"gyro inactive\"")
            }
        }
        Self::parse(out)
    }
}
#[test]
fn gyro_reuse() {
    let mut p = Profile::parse(include_str!("../examples/demo.vdf").into()).unwrap();
    for i in [1, 2, 0, 1] {
        p = p.select_gyro(0, i).unwrap();
        assert_eq!(p.gyro(0), i as i32);
        assert_eq!(p.gyro(1), 0)
    }
    assert_eq!(vdf::read(&p.text).unwrap().all("group").count(), 4)
}
