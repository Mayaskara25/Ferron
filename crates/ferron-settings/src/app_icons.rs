use cpui::Bitmap;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
pub fn load(id: &str) -> Option<Bitmap> {
    if !valid_id(id) {
        return None;
    }
    let mut roots = vec![
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            }),
    ];
    roots.extend(std::env::split_paths(
        &std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into()),
    ));
    let icon = roots
        .iter()
        .find_map(|base| {
            let source =
                fs::read_to_string(base.join("applications").join(format!("{id}.desktop"))).ok()?;
            source
                .lines()
                .find_map(|l| l.strip_prefix("Icon="))
                .map(str::to_string)
        })
        .unwrap_or_else(|| id.into());
    if Path::new(&icon).is_absolute() {
        return render(Path::new(&icon));
    }
    if !valid_id(&icon) {
        return None;
    }
    for root in roots {
        for size in ["64x64", "48x48", "128x128", "scalable", "256x256", "32x32"] {
            for ext in ["png", "svg"] {
                let path = root.join(format!("icons/hicolor/{size}/apps/{icon}.{ext}"));
                if path.is_file()
                    && let Some(bitmap) = render(&path)
                {
                    return Some(bitmap);
                }
            }
        }
        for relative in [
            format!("pixmaps/{icon}.png"),
            format!("pixmaps/{icon}.svg"),
            format!("icons/Adwaita/scalable/apps/{icon}.svg"),
            format!("icons/breeze/apps/48/{icon}.svg"),
            format!("icons/breeze/apps/32/{icon}.svg"),
        ] {
            if let Some(bitmap) = render(&root.join(relative)) {
                return Some(bitmap);
            }
        }
    }
    None
}
fn render(path: &Path) -> Option<Bitmap> {
    if !path.is_file() || path.metadata().ok()?.len() > 4 * 1024 * 1024 {
        return None;
    }
    if path.extension()?.to_str()? == "svg" {
        use resvg::{tiny_skia::*, usvg};
        let tree = usvg::Tree::from_data(&fs::read(path).ok()?, &Default::default()).ok()?;
        let mut pixels = Pixmap::new(64, 64)?;
        resvg::render(
            &tree,
            Transform::from_scale(64. / tree.size().width(), 64. / tree.size().height()),
            &mut pixels.as_mut(),
        );
        let mut data = pixels.take();
        for p in data.chunks_exact_mut(4) {
            let a = p[3] as u16;
            if a > 0 {
                for c in &mut p[..3] {
                    *c = (*c as u16 * 255 / a).min(255) as u8;
                }
            }
        }
        return Bitmap::from_rgba(64, 64, data);
    }
    let img = image::open(path).ok()?.thumbnail(64, 64).into_rgba8();
    Bitmap::from_rgba(img.width() as _, img.height() as _, img.into_raw())
}
