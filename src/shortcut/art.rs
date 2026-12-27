//! Install missing library images for this exact shortcut only.
use super::*;
use std::fs;
use std::os::windows::fs::MetadataExt;

const ART: [(&str, &str); 4] = [
    ("p", "portrait"),
    ("", "wide"),
    ("_hero", "hero"),
    ("_logo", "logo"),
];

fn exact_id(data: &[u8], exe: &Path) -> Option<u32> {
    let info = slot(data).ok()?;
    let mut fields = info.fields.iter().filter(|(k, _)| k == "exe");
    let raw = std::str::from_utf8(data.get(fields.next()?.1.clone())?).ok()?;
    if fields.next().is_some() || info.app < 0x80000000 {
        return None;
    }
    if !exe.is_absolute() || !equivalent(raw, exe) {
        return None;
    }
    Some(info.app)
}

fn fill(grid: &Path, assets: &Path, id: u32) -> std::io::Result<usize> {
    let _pins = catalog::pin_directories(grid, true)?;
    if fs::symlink_metadata(grid)?.file_attributes() & 0x400 != 0 {
        return Err(std::io::Error::other("Steam 图片目录是重解析点，已跳过"));
    }
    let files = fs::read_dir(grid)?
        .map(|entry| entry.map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()))
        .collect::<std::io::Result<Vec<_>>>()?;
    let long = (u64::from(id) << 32) | (2 << 24);
    let mut added = 0;
    for (suffix, name) in ART {
        let key = format!("{id}{suffix}");
        let legacy = format!("{long}{suffix}");
        if files.iter().any(|f| {
            f.rsplit_once('.').is_some_and(|(stem, ext)| {
                (stem == key || stem == legacy)
                    && matches!(
                        ext,
                        "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "bmp" | "apng"
                    )
            })
        }) {
            continue;
        }
        let bytes = fs::read(assets.join(format!("steam-{name}.png")))?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(std::io::Error::other("图库素材损坏"));
        }
        let dst = grid.join(format!("{key}.png"));
        let tmp = grid.join(format!(
            ".{key}-{}-{}.tmp",
            std::process::id(),
            crate::version()
        ));
        let mut f = fs::File::create_new(&tmp)?;
        let write = f.write_all(&bytes).and_then(|_| f.sync_all());
        drop(f);
        // Publish the complete file without replacing a concurrent custom image.
        let result = write.and_then(|_| fs::hard_link(&tmp, &dst));
        let _ = fs::remove_file(&tmp);
        match result {
            Ok(()) => added += 1,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Ok(added)
}

pub(crate) fn install() -> std::io::Result<usize> {
    let Some(file) = path() else { return Ok(0) };
    if !file.try_exists()? {
        return Ok(0);
    }
    let exe = std::env::current_exe()?;
    install_at(&file, &exe)
}
pub(super) fn install_at(file: &Path, exe: &Path) -> std::io::Result<usize> {
    let _pins = catalog::pin_directories(
        file.parent()
            .ok_or_else(|| std::io::Error::other("快捷方式目录不存在"))?,
        false,
    )?;
    let Some(id) = exact_id(&registration::read_library(file)?, exe) else {
        return Ok(0);
    };
    fill(&file.with_file_name("grid"), &root().join("assets"), id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_requires_matching_path_and_preserves_custom_files() {
        let data=b"\0shortcuts\0\00\0\x02appid\0\x2a\0\0\x80\x01AppName\0SISR Studio\0\x01Exe\0\"C:/Apps/SISR Studio.exe\"\0\x08\x08\x08";
        assert_eq!(
            exact_id(data, Path::new(r"c:\apps\SISR Studio.exe")),
            Some(2147483690)
        );
        assert_eq!(exact_id(data, Path::new(r"C:\other\SISR Studio.exe")), None);
        assert_eq!(
            exact_id(
                &data[..data.len() - 1],
                Path::new(r"C:\Apps\SISR Studio.exe")
            ),
            None
        );
        let path = std::env::temp_dir().join(format!(
            "sisr-art-{}-{}",
            std::process::id(),
            crate::version()
        ));
        fs::create_dir(&path).unwrap();
        let assets = Path::new("assets");
        let custom = path.join("2147483690_hero.JPG");
        fs::write(&custom, b"own").unwrap();
        assert_eq!(fill(&path, assets, 2147483690).unwrap(), 3);
        assert_eq!(fill(&path, assets, 2147483690).unwrap(), 0);
        assert_eq!(fs::read(custom).unwrap(), b"own");
        assert_eq!(fs::read_dir(&path).unwrap().count(), 4);
        for suffix in ["", "p", "_logo"] {
            assert!(path.join(format!("2147483690{suffix}.png")).is_file());
        }
        fs::remove_dir_all(path).unwrap();
    }
}
