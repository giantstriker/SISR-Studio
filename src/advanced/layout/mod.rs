//! Editing addresses are relative to the selected preset, never file offsets.
//! A step includes its occurrence, since duplicate activators and bindings
//! (and even repeated setting names) are meaningful in Valve KeyValues.
use super::{append, change, menu, next, quick, set, src};
use crate::{
    profile::{Profile, retarget},
    vdf::{Entry, quote, read},
};
mod commands;
mod groups;
pub(crate) use commands::{ACTS, Fire, GameAction, component, game_actions, modifier_mask};
pub(crate) use groups::{
    MODIFIERS, SOURCES, can_create_menu, inputs, menu_source, modes, shiftable, source_key,
};

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Zone {
    Layout,
    Preset,
    Source(String, bool),
    Menu(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Node {
    pub zone: Zone,
    path: Vec<(String, usize)>,
}

pub(crate) fn nth<'a>(parent: &'a Entry, name: &str, index: usize) -> Option<&'a Entry> {
    parent
        .children
        .iter()
        .filter(|e| e.name.eq_ignore_ascii_case(name))
        .nth(index)
}

fn unique<'a>(parent: &'a Entry, key: &str) -> Result<Option<&'a Entry>> {
    if nth(parent, key, 1).is_some() {
        return Err("同名分组不唯一，已保留原布局".into());
    }
    Ok(parent.get(key))
}

pub(crate) fn preset<'a>(root: &'a Entry, p: &Profile, set: usize) -> Result<&'a Entry> {
    let id = &p.sets.get(set).ok_or("无效操作集")?.id;
    let mut list = root.all("preset").filter(|e| e.text("id") == id);
    let pre = list.next().ok_or("无效操作集")?;
    if id.is_empty()
        || list.next().is_some()
        || p.layer.as_ref() == Some(id)
        || unique(pre, "id")?.is_none()
    {
        return Err("请选择唯一的基础操作集".into());
    }
    Ok(pre)
}

pub(crate) fn by_id<'a>(root: &'a Entry, id: &str) -> Result<&'a Entry> {
    let mut matches = root.all("group").filter(|g| g.text("id") == id);
    let group = matches.next().ok_or("输入源指向不存在的组")?;
    if id.is_empty() || matches.next().is_some() || unique(group, "id")?.is_none() {
        return Err("输入组编号重复".into());
    }
    Ok(group)
}

impl Zone {
    pub(crate) fn source(name: &str) -> Self {
        Self::Source(src(name).into(), false)
    }
    pub(crate) fn node(&self) -> Node {
        Node {
            zone: self.clone(),
            path: vec![],
        }
    }
    pub(crate) fn find<'a>(&self, root: &'a Entry, pre: &'a Entry) -> Result<Option<&'a Entry>> {
        match self {
            Self::Layout => Ok(Some(root)),
            Self::Preset => Ok(Some(pre)),
            Self::Menu(id) => {
                let g = by_id(root, id)?;
                if !menu(g) {
                    return Err("请选择虚拟菜单".into());
                }
                Ok(Some(g))
            }
            Self::Source(source, shifted) => {
                let Some(links) = unique(pre, "group_source_bindings")? else {
                    return Ok(None);
                };
                let mut it = links
                    .children
                    .iter()
                    .filter(|l| quick::bound(l, source, "active", *shifted));
                let Some(link) = it.next() else {
                    return Ok(None);
                };
                if it.next().is_some() || unique(links, &link.name)?.is_none() {
                    return Err("同一输入存在多个活动组，无法选定目标".into());
                }
                by_id(root, &link.name).map(Some)
            }
        }
    }
}

impl Node {
    pub(crate) fn key(&self) -> &str {
        self.path.last().map_or("", |(k, _)| k)
    }
    pub(crate) fn parent(&self) -> Self {
        let mut n = self.clone();
        n.path.pop();
        n
    }
    pub(crate) fn pos(&self) -> usize {
        self.path.last().map_or(0, |(_, i)| *i)
    }
    pub(crate) fn child(&self, name: &str) -> Self {
        self.at(name, 0)
    }
    pub(crate) fn at(&self, name: &str, index: usize) -> Self {
        let mut n = self.clone();
        n.path.push((name.to_owned(), index));
        n
    }
    pub(crate) fn get<'a>(&self, root: &'a Entry, pre: &'a Entry) -> Option<&'a Entry> {
        let mut now = self.zone.find(root, pre).ok()??;
        for (key, index) in &self.path {
            now = nth(now, key, *index)?;
        }
        Some(now)
    }
    pub(crate) fn value<'a>(&self, root: &'a Entry, pre: &'a Entry) -> Option<&'a str> {
        self.get(root, pre)?.value.as_deref()
    }

    fn verify(&self) -> Result<()> {
        let Some((first, _)) = self.path.first() else {
            return Err("请选择要修改的项目".into());
        };
        let allowed = match self.zone {
            Zone::Layout => first == "settings",
            Zone::Preset => matches!(first.as_str(), "settings" | "switch_bindings"),
            _ => matches!(first.as_str(), "settings" | "inputs" | "gameactions"),
        };
        if !allowed
            || self.path.len() > 18
            || self
                .path
                .iter()
                .any(|(k, _)| k.is_empty() || k.chars().any(char::is_control))
        {
            return Err("不能修改布局的结构字段".into());
        }
        Ok(())
    }

    // Repeated activators or binding leaves are legal and addressed by
    // occurrence. A duplicated structural block has no unambiguous target.
    fn check_path(&self, root: &Entry, pre: &Entry) -> Result<()> {
        self.verify()?;
        let Some(mut parent) = self.zone.find(root, pre)? else {
            return Ok(());
        };
        for (key, index) in self.path.iter().take(self.path.len() - 1) {
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "settings"
                    | "inputs"
                    | "activators"
                    | "disabled_activators"
                    | "bindings"
                    | "gameactions"
                    | "switch_bindings"
            ) && nth(parent, key, 1).is_some()
            {
                return Err("同名分组不唯一，已保留原布局".into());
            }
            let Some(child) = nth(parent, key, *index) else {
                break;
            };
            parent = child;
        }
        Ok(())
    }

    /// Ensure all enclosing blocks exist only after an explicit user edit.
    /// Never normalize the rest of the document or clear an unknown sibling.
    fn patch(&self, p: &Profile, i: usize, token: Option<&str>, insert: bool) -> Result<Profile> {
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        self.check_path(&root, pre)?;
        let old = self.get(&root, pre);
        if !insert && old.is_some_and(|e| token == Some(&p.text[e.span.clone()])) {
            return change(p, vec![]);
        }
        if !insert && token.is_none() && old.is_none() {
            return Err("目标已变化，请重新选择".into());
        }
        let private = self.zone.prepare(p, i, &root, pre)?;
        let p = private.as_ref().unwrap_or(p);
        let root = read(&p.text)?;
        let pre = preset(&root, p, i)?;
        let mut parent = self
            .zone
            .find(&root, pre)?
            .ok_or("当前布局未启用此输入组")?;
        for (depth, (key, index)) in self.path.iter().enumerate() {
            let last = depth + 1 == self.path.len();
            if parent.value.is_some() {
                return Err("选中的字段不是分组".into());
            }
            if let Some(e) = nth(parent, key, *index)
                && !(last && insert)
            {
                if last {
                    let edit = match token {
                        None => (e.key_start..e.span.end, String::new()),
                        Some(v) if e.value.is_some() => (e.span.clone(), v.to_owned()),
                        _ => return Err("不能覆盖分组".into()),
                    };
                    return change(p, vec![edit]);
                }
                parent = e;
            } else {
                let mut text = token.ok_or("目标已变化，请重新选择")?.to_string();
                for (j, (k, n)) in self.path[depth..].iter().enumerate().rev() {
                    if !(insert && depth + j + 1 == self.path.len())
                        && *n
                            != if j == 0 {
                                parent
                                    .children
                                    .iter()
                                    .filter(|e| e.name.eq_ignore_ascii_case(k))
                                    .count()
                            } else {
                                0
                            }
                    {
                        return Err("目标已变化，请重新选择".into());
                    }
                    text = if depth + j + 1 == self.path.len() {
                        format!("{} {text}", quote(k))
                    } else {
                        format!("{} {{ {text} }}", quote(k))
                    };
                }
                return change(p, vec![append(parent, text)]);
            }
        }
        Err("请选择要修改的项目".into())
    }

    pub(crate) fn put(&self, p: &Profile, i: usize, value: &str) -> Result<Profile> {
        validate_text(value)?;
        self.patch(p, i, Some(&quote(value)), false)
    }
    pub(crate) fn remove(&self, p: &Profile, i: usize) -> Result<Profile> {
        self.patch(p, i, None, false)
    }
}

fn validate_text(text: &str) -> Result<()> {
    if text.len() > 4096 || text.chars().any(char::is_control) {
        return Err("请输入不含控制字符的单行文字".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
