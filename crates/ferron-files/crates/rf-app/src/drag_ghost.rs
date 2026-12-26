//! Linux file drags started by rustyfiles: an in-window drop and a Wayland drag source (issue 3920).

use std::path::PathBuf;

use gpui::*;
use rf_ui::{FluentBuilder as _, Icon, IconName as L, h_flex};

use crate::gpui_platform_windows::dnd_hint;
use crate::theme::{self, Palette};

pub(crate) fn view(items: &[(PathBuf, bool)], cx: &mut App) -> Entity<DragGhost> {
    let (first, is_dir) = &items[0];
    let ghost = DragGhost {
        name: first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| first.to_string_lossy().into_owned()),
        is_dir: *is_dir,
        more: items.len() - 1,
    };
    cx.new(|_| ghost)
}

fn held_keys(window: &Window) -> (bool, bool) {
    let modifiers = window.modifiers();
    if window.is_window_active() {
        (modifiers.control, modifiers.shift)
    } else {
        (false, false)
    }
}

pub(crate) struct DragGhost {
    name: String,
    is_dir: bool,
    more: usize,
}

impl Render for DragGhost {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_window(window);
        let (ctrl, shift) = held_keys(window);
        let effect = match dnd_hint::shown(dnd_hint::current(), ctrl, shift) {
            dnd_hint::MOVE => Some(L::ArrowRight),
            dnd_hint::COPY => Some(L::Plus),
            _ => None,
        };
        h_flex()
            .gap_1p5()
            .px_2()
            .py_1()
            .max_w(px(280.))
            .rounded(theme::RADIUS)
            .bg(palette.card_bg)
            .border_1()
            .border_color(palette.border)
            .shadow_lg()
            .opacity(0.94)
            .text_sm()
            .text_color(palette.text)
            .child(Icon::new(if self.is_dir { L::Folder } else { L::File }).size(px(16.)).text_color(palette.text_secondary))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(self.name.clone()))
            .when(self.more > 0, |d| {
                d.child(div().flex_shrink_0().px_1p5().rounded_full().bg(palette.accent).text_color(palette.accent_text).text_xs().child(format!("+{}", self.more)))
            })
            .when_some(effect, |d, icon| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .size(px(18.))
                        .rounded_full()
                        .bg(palette.accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(12.)).text_color(palette.accent_text)),
                )
            })
    }
}

pub(crate) fn layer() -> AnyElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && cx.has_active_drag() {
                    dnd_hint::clear();
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && cx.has_active_drag() {
                    let (ctrl, shift) = held_keys(window);
                    dnd_hint::set_drop_keys(ctrl, shift);
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}
