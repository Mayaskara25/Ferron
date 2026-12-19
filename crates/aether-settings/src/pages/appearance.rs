use std::rc::Rc;

use aether_themes::{ThemePalette, typography};
use gpui_kit::{
    base::Selectable,
    component::{Theme, ThemeConfig, button::Button},
    component::scroll::ScrollableElement,
    *,
};

pub fn render(
    current: SharedString,
    themes: Vec<Rc<ThemeConfig>>,
    error: Option<String>,
    palette: ThemePalette,
    wallpaper: AnyElement,
    on_change: impl Fn(Rc<ThemeConfig>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_change: Rc<dyn Fn(Rc<ThemeConfig>, &mut Window, &mut App)> = Rc::new(on_change);
    let theme_cards = themes
        .into_iter()
        .map(|theme| theme_option(theme, &current, Rc::clone(&on_change)));

    div()
        .font_family(typography::LABEL)
        .flex()
        .size_full()
        .min_h_0()
        .overflow_y_scrollbar()
        .child(
            div().w_full().flex().justify_center().child(
                div()
                    .w_full()
                    .max_w(px(1100.0))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_6()
                    .child(
                        div()
                            .font_family(typography::HEADING)
                            .text_xl()
                            .child("Appearance"),
                    )
                    .child(
                        div()
                            .font_family(typography::LABEL)
                            .text_sm()
                            .child(format!("Current theme: {current}")),
                    )
                    .children(error.map(|error| {
                        div()
                            .font_family(typography::LABEL)
                            .text_sm()
                            .text_color(rgb(palette.danger))
                            .child(format!("Could not update the Aether theme: {error}"))
                    }))
                    .child(
                        div()
                            .id("appearance-theme-list")
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .children(theme_cards),
                    )
                    .child(wallpaper),
            ),
        )
        .into_any_element()
}

fn theme_option(
    theme: Rc<ThemeConfig>,
    current: &SharedString,
    on_change: Rc<dyn Fn(Rc<ThemeConfig>, &mut Window, &mut App)>,
) -> AnyElement {
    let mut preview_theme = Theme::default();
    preview_theme.apply_config(&theme);
    let palette = ThemePalette::from_theme(&preview_theme);
    let name = theme.name.clone();
    let selected = name == *current;

    div()
        .w(px(190.0))
        .flex_shrink_0()
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(rgb(if selected {
            palette.accent
        } else {
            palette.border
        }))
        .bg(rgb(palette.surface_background))
        .child(
            div()
                .h(px(64.0))
                .p_2()
                .flex()
                .flex_col()
                .justify_between()
                .rounded_sm()
                .border_1()
                .border_color(rgb(palette.border))
                .bg(rgb(palette.background))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(palette.foreground))
                        .child(name.clone()),
                )
                .child(
                    div()
                        .w(px(42.0))
                        .h(px(5.0))
                        .rounded_full()
                        .bg(rgb(palette.accent)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(palette.muted_foreground))
                        .child(if theme.mode.is_dark() {
                            "Dark"
                        } else {
                            "Light"
                        }),
                )
                .child(
                    Button::new(format!("theme-{}", name.replace(' ', "-")))
                        .label(if selected { "Selected" } else { "Apply" })
                        .selected(selected)
                        .on_click(move |_, window, cx| {
                            on_change(Rc::clone(&theme), window, cx);
                        }),
                ),
        )
        .into_any_element()
}
