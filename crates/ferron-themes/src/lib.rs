pub mod assets;
mod palette;
mod registry;
pub mod typography;
mod wallpaper;

pub use palette::{ThemeKind, ThemePalette, ThemeService};
pub use registry::init;
pub use wallpaper::{WallpaperConfig, settings_path};
