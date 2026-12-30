use std::{env, fs, path::PathBuf};

fn main() {
    let dir = PathBuf::from("../ferron-themes/assets/wallpaper");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut photos: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.is_file()
                && matches!(
                    path.extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .as_str(),
                    "jpg" | "jpeg" | "png" | "webp"
                )
        })
        .collect();
    photos.sort();
    let mut source = String::from("&[\n");
    for path in photos {
        let name = path.file_name().unwrap();
        source.push_str(&format!(
            "({name:?}, include_bytes!({:?}) as &[u8]),\n",
            path.canonicalize().unwrap()
        ));
    }
    source.push(']');
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("wallpapers.rs"),
        source,
    )
    .unwrap();
}
