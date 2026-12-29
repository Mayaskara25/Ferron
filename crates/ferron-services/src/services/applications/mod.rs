pub mod dbus;
pub mod manager;
mod focus;

pub use dbus::ApplicationsService;
pub use manager::{ApplicationInfo, ApplicationManager};

/// Normalize desktop IDs and window classes consistently across the dock and launcher.
pub fn canonical_app_id(id: &str) -> String {
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    match id.to_ascii_lowercase().as_str() {
        "code" | "code-url-handler" | "vscode" => "vscode".into(),
        "nautilus" | "org.gnome.nautilus" => "org.gnome.Nautilus".into(),
        "google-chrome" | "google-chrome-stable" => "google-chrome".into(),
        "brave-browser" | "brave-browser-stable" => "brave-browser".into(),
        "firefox" | "org.mozilla.firefox" => "firefox".into(),
        "ferron-settings" | "ferron-settings-cpui" => "ferron-settings-cpui".into(),
        _ => id.to_owned(),
    }
}
