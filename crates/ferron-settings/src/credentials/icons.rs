pub use crate::app_icons::load;
use crate::app_icons::valid_id;

pub fn identity(hint: &str, title: &str) -> (String, String) {
    if hint.eq_ignore_ascii_case("code") {
        return ("Visual Studio Code".into(), "vscode".into());
    }
    let key = format!("{hint} {title}").to_lowercase();
    for (patterns, name, id) in [
        (
            &[
                "visual studio code",
                "vscode",
                "code safe storage",
                "com.visualstudio.code",
            ][..],
            "Visual Studio Code",
            "vscode",
        ),
        (&["brave"], "Brave", "brave-browser"),
        (&["chromium"], "Chromium", "chromium"),
        (&["chrome"], "Google Chrome", "google-chrome"),
        (&["firefox"], "Firefox", "firefox"),
        (&["github", "git:", "git "], "Git", "git"),
        (&["discord"], "Discord", "discord"),
        (&["spotify"], "Spotify", "spotify"),
        (&["slack"], "Slack", "slack"),
        (&["networkmanager"], "Network Manager", "network-wireless"),
        (
            &["ferron-settings"],
            "Ferron Passwords",
            "ferron-settings-cpui",
        ),
    ] {
        if patterns.iter().any(|pattern| key.contains(pattern)) {
            return (name.into(), id.into());
        }
    }
    if valid_id(hint) {
        (hint.to_owned(), hint.trim_end_matches(".desktop").into())
    } else {
        ("Saved credential".into(), String::new())
    }
}
#[test]
fn maps_apps_without_using_untrusted_paths() {
    assert_eq!(identity("", "Code Safe Storage").1, "vscode");
    assert_eq!(identity("brave", "Safe Storage").1, "brave-browser");
    assert!(!valid_id("../../tmp/file"));
}
