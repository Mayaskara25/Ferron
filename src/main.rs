use std::time::Duration;

use ferron_themes::ThemeKind;
use gpui::{
    App, Context, FontWeight, Window, WindowKind, WindowOptions, div, layer_shell::*, prelude::*,
    px, rgb,
};
use gpui_platform::application;

struct FerronShell {
    theme: ThemeKind,
}

impl Render for FerronShell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let (background, foreground) = match self.theme {
            ThemeKind::Black => (0x20232b, 0xffffff),
            ThemeKind::White => (0xe9ebef, 0x303740),
        };
        div()
            .font_family(ferron_themes::typography::UI)
            .size_full()
            .flex()
            .items_center()
            .px_4()
            .rounded_xl()
            .bg(rgb(background))
            .text_color(rgb(foreground))
            .font_weight(FontWeight::MEDIUM)
            .child("Ferron shell running on Ferron")
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let initial_theme = ThemeKind::load_saved().expect("Failed to load the saved Ferron theme");
        let shell = cx.new(|_| FerronShell {
            theme: initial_theme,
        });
        let shell_for_theme_updates = shell.downgrade();
        cx.spawn(async move |cx| {
            let mut current_theme = initial_theme;
            let mut last_error = None;
            loop {
                futures_timer::Delay::new(Duration::from_millis(500)).await;

                match ThemeKind::load_saved() {
                    Ok(theme) => {
                        last_error = None;
                        if theme != current_theme {
                            if shell_for_theme_updates
                                .update(cx, |shell, cx| {
                                    shell.theme = theme;
                                    cx.notify();
                                })
                                .is_err()
                            {
                                break;
                            }
                            current_theme = theme;
                        }
                    }
                    Err(error) => {
                        let error = error.to_string();
                        if last_error.as_deref() != Some(error.as_str()) {
                            eprintln!("Failed to reload the saved Ferron theme: {error}");
                            last_error = Some(error);
                        }
                    }
                }
            }
        })
        .detach();

        cx.open_window(
            WindowOptions {
                titlebar: None,
                window_background: gpui::WindowBackgroundAppearance::Transparent,
                kind: WindowKind::LayerShell(LayerShellOptions {
                    namespace: "ferron".to_string(),
                    layer: Layer::Top,
                    anchor: Anchor::LEFT | Anchor::RIGHT | Anchor::TOP,
                    exclusive_zone: Some(px(52.)),
                    margin: Some((px(8.), px(12.), px(0.), px(12.))),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    ..Default::default()
                }),
                window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds {
                    origin: gpui::point(px(0.), px(0.)),
                    size: gpui::Size::new(px(800.), px(40.)),
                })),
                ..Default::default()
            },
            move |_, _| shell,
        )
        .expect("failed to open Ferron layer-shell window");
    });
}

// From the repository root:
// cargo build --release --manifest-path crates/compositor/Cargo.toml
// cargo build --release -p ferron-shell
// sudo install -Dm755 crates/compositor/target/release/ferron /usr/local/bin/ferron
// sudo install -Dm755 target/release/ferron-shell /usr/local/bin/ferron-shell
