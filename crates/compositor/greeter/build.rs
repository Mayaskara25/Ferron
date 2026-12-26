use resvg::{tiny_skia, usvg};
use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for name in [
        "sleep", "restart", "shutdown", "session", "ferron", "chevron",
    ] {
        let file = if name == "ferron" {
            "../../ferron-themes/assets/icons/ferron.svg".to_owned()
        } else {
            format!("icons/{name}.svg")
        };
        println!("cargo:rerun-if-changed={file}");
        let tree = usvg::Tree::from_data(&fs::read(file).unwrap(), &Default::default()).unwrap();
        let mut pixels = tiny_skia::Pixmap::new(48, 48).unwrap();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(2., 2.),
            &mut pixels.as_mut(),
        );
        pixels.save_png(out.join(format!("{name}.png"))).unwrap();
    }
}
