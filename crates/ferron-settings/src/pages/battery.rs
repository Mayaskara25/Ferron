use ferron_themes::typography;
use gpui_kit::*;

pub fn render() -> AnyElement {
    div()
        .flex()
        .size_full()
        .items_center()
        .justify_center()
        .font_family(typography::HEADING)
        .child("Battery Settings")
        .into_any_element()
}
