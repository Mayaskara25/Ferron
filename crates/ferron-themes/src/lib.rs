pub mod assets;
mod palette;
#[cfg(feature = "gpui")]
mod registry;
#[cfg(feature = "gpui")]
mod service;
pub mod typography;
mod wallpaper;

pub use palette::ThemeKind;
#[cfg(feature = "gpui")]
pub use registry::init;
#[cfg(feature = "gpui")]
pub use service::{ThemePalette, ThemeService};
pub use wallpaper::{WallpaperConfig, settings_path};
