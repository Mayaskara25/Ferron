use std::{path::PathBuf, rc::Rc};

use aether_themes::{ThemePalette, WallpaperConfig, typography};
use gpui_kit::{base::Selectable, component::button::Button, *};

pub fn render_section(
    config: WallpaperConfig,
    error: Option<String>,
    palette: ThemePalette,
    on_add: impl Fn(&mut Window, &mut App) + 'static,
    on_apply: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
    on_remove: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_apply: Rc<dyn Fn(PathBuf, &mut Window, &mut App)> = Rc::new(on_apply);
    let on_remove: Rc<dyn Fn(PathBuf, &mut Window, &mut App)> = Rc::new(on_remove);

    let current_label = config
        .current
        .as_deref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "None".to_string());

    let current_path = config.current.clone();
    let is_empty = config.wallpapers.is_empty();
    let cards = config
        .wallpapers
        .into_iter()
        .enumerate()
        .map(|(idx, path)| {
            let selected = current_path.as_ref() == Some(&path);
            wallpaper_card(
                idx,
                path,
                selected,
                palette,
                Rc::clone(&on_apply),
                Rc::clone(&on_remove),
            )
        });

    div()
        .font_family(typography::LABEL)
        .flex()
        .flex_col()
        .gap_4()
        .w_full()
        .px_4()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .font_family(typography::HEADING)
                                .text_xl()
                                .child("Wallpaper"),
                        )
                        .child(
                            div()
                                .font_family(typography::LABEL)
                                .text_sm()
                                .text_color(rgb(palette.muted_foreground))
                                .child(format!("Current wallpaper: {current_label}")),
                        ),
                )
                .child(
                    Button::new("wallpaper-add-button")
                        .label("Add Wallpaper")
                        .on_click(move |_, window, cx| on_add(window, cx)),
                ),
        )
        .children(error.map(|error| {
            div()
                .font_family(typography::LABEL)
                .text_sm()
                .text_color(rgb(palette.danger))
                .child(format!("Could not update wallpaper: {error}"))
        }))
        .child(if is_empty {
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(rgb(palette.border))
                .bg(rgb(palette.surface_background))
                .p_6()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(palette.muted_foreground))
                        .child("No wallpapers added yet. Click \"Add Wallpaper\" to choose an image and apply it."),
                )
                .into_any_element()
        } else {
            div()
                .id("wallpaper-grid")
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap_3()
                        .children(cards),
                )
                .into_any_element()
        })
        .into_any_element()
}

fn wallpaper_card(
    idx: usize,
    path: PathBuf,
    selected: bool,
    palette: ThemePalette,
    on_apply: Rc<dyn Fn(PathBuf, &mut Window, &mut App)>,
    on_remove: Rc<dyn Fn(PathBuf, &mut Window, &mut App)>,
) -> AnyElement {
    let label = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let apply_path = path.clone();
    let remove_path = path.clone();

    div()
        .w(px(210.0))
        .flex_shrink_0()
        .p_2()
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
                .h(px(118.0))
                .w_full()
                .overflow_hidden()
                .rounded_sm()
                .border_1()
                .border_color(rgb(palette.border))
                .bg(rgb(palette.background))
                .child(img(path).size_full().object_fit(ObjectFit::Cover)),
        )
        .child(
            div()
                .text_xs()
                .truncate()
                .text_color(rgb(palette.foreground))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    Button::new(format!("wallpaper-remove-{idx}"))
                        .label("Remove")
                        .on_click(move |_, window, cx| {
                            on_remove(remove_path.clone(), window, cx);
                        }),
                )
                .child(
                    Button::new(format!("wallpaper-apply-{idx}"))
                        .label(if selected { "Selected" } else { "Apply" })
                        .selected(selected)
                        .on_click(move |_, window, cx| {
                            on_apply(apply_path.clone(), window, cx);
                        }),
                ),
        )
        .into_any_element()
}
