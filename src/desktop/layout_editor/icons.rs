//! Local Steam artwork is optional. One worker per open gallery owns directory
//! access and PNG decoding. The UI only holds the visible page and the usual
//! Desk refresh timer collects completed pages.
use super::*;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};

const COLS: usize = 7;
const ROWS: usize = 5;
const LIMIT: usize = COLS * ROWS;
const CATEGORIES: &[(&str, &str)] = &[
    ("wpn", "武器"),
    ("ammo", "弹药"),
    ("magic", "魔法"),
    ("act", "动作"),
    ("move", "移动"),
    ("inv", "物品"),
    ("menu", "菜单"),
    ("target", "目标"),
    ("vehicle", "载具"),
    ("input", "输入"),
    ("setting", "设置"),
    ("media", "媒体"),
    ("social", "社交"),
    ("utility", "工具"),
    ("", "其他"),
];

struct Thumb(String, Option<Image>);
struct Request {
    token: usize,
    category: usize,
    first: usize,
}
struct Reply {
    token: usize,
    counts: [usize; CATEGORIES.len()],
    icons: Vec<(String, Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>)>,
}
pub(super) struct Gallery {
    request: mpsc::Sender<Request>,
    replies: mpsc::Receiver<Reply>,
    token: Arc<AtomicUsize>,
    counts: [usize; CATEGORIES.len()],
    category: usize,
    first: usize,
    icons: Vec<Thumb>,
    loading: bool,
    failed: bool,
}

fn category(name: &str) -> Option<usize> {
    if name.len() > 128 {
        return None;
    }
    let stem = name.strip_prefix("ghost_")?.strip_suffix(".png")?;
    let mut bits = stem.split('_');
    let id = bits.next()?;
    let group = bits.next()?;
    let key = bits.next()?;
    if id.is_empty()
        || group.is_empty()
        || key.is_empty()
        || bits.next().is_some()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || !group.bytes().all(|b| b.is_ascii_alphabetic())
        || !key.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(
        CATEGORIES
            .iter()
            .position(|&(g, _)| g == group)
            .unwrap_or(CATEGORIES.len() - 1),
    )
}

fn files(steam: &Path) -> [Vec<PathBuf>; CATEGORIES.len()] {
    let mut lists = std::array::from_fn(|_| Vec::new());
    if !steam.is_absolute() {
        return lists;
    }
    // Prefer the current client. Legacy clients keep a second, nearly
    // identical copy under tenfoot.
    for sub in [
        "steamui/images/controller",
        "tenfoot/resource/images/library/controller/binding_icons",
    ] {
        let Ok(dir) = std::fs::read_dir(steam.join(sub)) else {
            continue;
        };
        for file in dir.flatten().take(8192) {
            if let Some(id) = file.file_name().to_str().and_then(category)
                && file.file_type().is_ok_and(|t| t.is_file())
            {
                lists[id].push(file.path());
            }
        }
        if lists.iter().any(|list| !list.is_empty()) {
            break;
        }
    }
    for group in &mut lists {
        group.sort_unstable();
    }
    lists
}

pub(super) fn preview(steam:&str,name:&str,colors:Option<[u32;2]>)->Option<slint::Image>{
    let mut pic=pixels(steam,name)?;
    if let Some([_,fg])=colors{
        tint(pic.make_mut_slice(),fg);
    }
    Some(slint::Image::from_rgba8(pic))
}
pub(crate) fn pixels(steam:&str,name:&str)->Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>{
    category(name)?;
    let root=Path::new(steam);
    if !root.is_absolute(){return None}
    ["steamui/images/controller","tenfoot/resource/images/library/controller/binding_icons"]
        .iter().find_map(|dir|decode(&root.join(dir).join(name)))
}
fn decode(path: &Path) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    use std::io::{Cursor, Read};
    const CAP: u64 = 512 * 1024;
    let mut bytes = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(CAP + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > CAP {
        return None;
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits {
        bytes: 4 * 1024 * 1024,
    });
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width > 512
        || info.height > 512
        || info.bit_depth != png::BitDepth::Eight
        || info.color_type != png::ColorType::Rgba
    {
        return None;
    }
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(info.width, info.height);
    let frame = reader.next_frame(buffer.make_mut_bytes()).ok()?;
    (frame.width == buffer.width() && frame.height == buffer.height()).then_some(buffer)
}

impl Gallery {
    pub(super) fn open(steam: &str, current: &str) -> Result<Self> {
        let steam = PathBuf::from(steam);
        let (request, worker) = mpsc::channel::<Request>();
        let (send, replies) = mpsc::sync_channel(1);
        let token = Arc::new(AtomicUsize::new(0));
        let latest = token.clone();
        std::thread::Builder::new()
            .name("studio-icons".into())
            .spawn(move || {
                let paths = files(&steam);
                let counts = std::array::from_fn(|i| paths[i].len());
                'load: while let Ok(req) = worker.recv() {
                    let mut icons = vec![];
                    for file in paths[req.category].iter().skip(req.first).take(LIMIT) {
                        if req.token != latest.load(Ordering::Acquire) {
                            continue 'load;
                        }
                        let Some(name) = file.file_name().and_then(|s| s.to_str()) else {
                            continue;
                        };
                        icons.push((name.to_string(), decode(file)));
                    }
                    if send
                        .send(Reply {
                            token: req.token,
                            counts,
                            icons,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|_| "无法读取 Steam 图标")?;
        let mut g = Self {
            request,
            replies,
            token,
            category: category(current).unwrap_or_default(),
            counts: [0; CATEGORIES.len()],
            first: 0,
            icons: Vec::new(),
            loading: false,
            failed: false,
        };
        g.load();
        Ok(g)
    }
    fn load(&mut self) {
        self.icons.clear();
        let token = self.token.fetch_add(1, Ordering::AcqRel) + 1;
        self.loading = self
            .request
            .send(Request {
                token,
                category: self.category,
                first: self.first,
            })
            .is_ok();
        self.failed = !self.loading;
    }
    pub(super) fn poll(&mut self) -> bool {
        if !self.loading {
            return false;
        }
        loop {
            match self.replies.try_recv() {
                Ok(r) if r.token == self.token.load(Ordering::Acquire) => {
                    self.icons = r
                        .icons
                        .into_iter()
                        .map(|(n, p)| Thumb(n, p.map(Image::from_rgba8)))
                        .collect();
                    self.counts = r.counts;
                    self.loading = false;
                    return true;
                }
                Ok(_) => continue,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = false;
                    self.failed = true;
                    return true;
                }
            }
        }
    }
    pub(super) fn select(&mut self, i: usize) {
        if i < CATEGORIES.len() && i != self.category {
            self.category = i;
            self.first = 0;
            self.load();
        }
    }
    pub(super) fn turn(&mut self, by: i32) {
        let next = self
            .first
            .saturating_add_signed(by.signum() as isize * LIMIT as isize);
        if next != self.first && next < self.counts[self.category] {
            self.first = next;
            self.load();
        }
    }
    pub(super) fn name(&self, i: usize) -> Option<&str> {
        self.icons
            .get(i)
            .and_then(|Thumb(name, image)| image.as_ref().map(|_| name.as_str()))
    }
    pub(super) fn draw(&self, f: &mut Frame, x: i32, y: i32, w: i32, h: i32, current: &str) {
        let line = ((h - 46) / CATEGORIES.len() as i32).clamp(20, 36);
        for (i, (_, s)) in CATEGORIES.iter().enumerate() {
            let label = if self.counts[i] > 0 {
                format!("{}   {}", tr(s), self.counts[i])
            } else {
                tr(s)
            };
            let button = f.btn(
                x,
                y + i as i32 * line,
                140,
                line - 2,
                label,
                format!("le:category:{i}"),
                if i == self.category { BLUE } else { ROW },
            );
            button.font = 12;
            button.verbatim = true;
        }
        let left = x + 154;
        let dx = (w - 154) / COLS as i32;
        let dy = ((h - 46) / ROWS as i32).min(116);
        for (i, Thumb(name, image)) in self.icons.iter().enumerate() {
            let tx = left + i as i32 % COLS as i32 * dx;
            let ty = y + i as i32 / COLS as i32 * dy;
            let active = name == current;
            let Some(pic) = image else {
                f.text(tx, ty, dx - 6, dy - 6, "预览失败", 11, DIM).align = 1;
                continue;
            };
            f.btn(
                tx,
                ty,
                dx - 6,
                dy - 6,
                "",
                format!("le:icon:{i}"),
                if active { BLUE } else { ROW },
            );
            let edge = (dx.min(dy) - 20).clamp(26, 79).min(dx - 6);
            let image = f.tile(
                tx + (dx - 6 - edge) / 2,
                ty + (dy - 6 - edge) / 2,
                edge,
                edge,
                0,
            );
            image.kind = 1;
            image.photo = pic.clone();
        }
        if self.loading || self.failed || self.icons.is_empty() {
            let text = if self.loading {
                "正在读取图标…"
            } else if self.failed || self.counts.iter().all(|&n| n == 0) {
                "未找到本机 Steam 图标，返回后仍可填写文件名。"
            } else {
                "此类别没有可用图标"
            };
            f.text(left, y + 52, w - 160, 34, text, 13, DIM).align = 1;
        }
        let count = self.counts[self.category];
        if count > LIMIT {
            let ty = y + h - 40;
            let left = left.min(x + w - 317);
            let after = (self.first + LIMIT).min(count);
            f.btn(
                left,
                ty,
                92,
                30,
                "上一页",
                if self.first > 0 { "le:prev" } else { "" },
                KEY,
            )
            .font = 12;
            f.text(
                left + 95,
                ty,
                128,
                30,
                format!("{} – {after}  /  {count}", self.first + 1),
                12,
                INK,
            )
            .align = 1;
            f.btn(
                left + 225,
                ty,
                92,
                30,
                "下一页",
                if after < count { "le:next" } else { "" },
                KEY,
            )
            .font = 12;
        }
    }
}

impl Drop for Gallery {
    fn drop(&mut self) {
        self.token.fetch_add(1, Ordering::AcqRel);
    }
}

#[test]
fn only_local_steam_icon_filenames() {
    for bad in [
        "file.png",
        "ghost_123_etc_1.PnG",
        "ghost_12_a_0:.png",
        "ghost_3_wpn_..\\x.png",
        "../ghost_3_wpn_1.png",
        "ghost_a_wpn_1.png",
    ] {
        assert!(category(bad).is_none());
    }
    assert_eq!(category("ghost_040_act_0321a.png"), Some(3));
    assert_eq!(category("ghost_010_wpn_0070.png"), Some(0));
}

#[test]
fn selected_icon_decodes_from_installed_art_without_exposing_arbitrary_paths() {
    let Some(dir) = std::env::var_os("SISR_QA_ICON_STEAM") else {
        return;
    };
    let groups = files(Path::new(&dir));
    let mut count = 0;
    for (i, list) in groups.iter().enumerate() {
        for path in list {
            let name = path.file_name().unwrap().to_str().unwrap();
            assert_eq!(category(name), Some(i));
            assert!(decode(path).is_some());
            count += 1;
        }
    }
    println!("local Steam art: {count} PNGs verified");
    assert!(count > 0);
}

#[test]
fn missing_steam_install_is_an_empty_gallery() {
    assert!(files(Path::new("")).iter().all(Vec::is_empty));
    assert!(files(Path::new("../")).iter().all(Vec::is_empty));
}

fn tint(pixels: &mut [slint::Rgba8Pixel], color: u32) {
    let [_, r, g, b] = color.to_be_bytes();
    for p in pixels {
        *p = slint::Rgba8Pixel::new(r, g, b, p.a);
    }
}

#[test]
fn preview_keeps_transparent_and_antialiased_edges() {
    let mut pixels = [0, 128, 255].map(|a| slint::Rgba8Pixel::new(255,255,255,a));
    tint(&mut pixels, 0xffb547);
    for (p, alpha) in pixels.iter().zip([0, 128, 255]) {
        assert_eq!([p.r,p.g,p.b,p.a], [255,181,71,alpha]);
    }
}
