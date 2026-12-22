mod app;
mod components;
mod pages;
mod services;
use gpui_kit::component::input::InputState;
use gpui_kit::*;

fn main() {
    let niri_blur = std::env::var_os("FERRON_NO_BLUR").is_none();

    application()
        .with_assets(ferron_themes::assets::FerronAssets)
        .run(move |cx| {
            init(cx);
            ferron_themes::init(cx).expect("Failed to load the saved Ferron theme");

            cx.open_window(
                WindowOptions {
                    app_id: Some("ferron-settings".to_string()),
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: point(px(100.0), px(100.0)),
                        size: Size::new(px(900.0), px(650.0)),
                    })),
                    window_background: if niri_blur {
                        WindowBackgroundAppearance::Blurred
                    } else {
                        WindowBackgroundAppearance::Opaque
                    },
                    window_decorations: Some(WindowDecorations::Server),
                    ..Default::default()
                },
                |window, cx| {
                    let search_input =
                        cx.new(|cx| InputState::new(window, cx).placeholder("Search settings"));

                    let wifi_search_input =
                    cx.new(|cx| InputState::new(window, cx).placeholder("Search networks..."));
                    
                    let wifi_password_input =  
                                        cx.new(|cx| InputState::new(window, cx).placeholder("Search networks..."));

                    let view = cx.new(|cx| {
                        app::SettingsApp::new(
                            app::SettingsAppConfig {
                                search_input,
                                wifi_search_input,
                                wifi_password_input,
                                niri_blur,
                            },
                            cx,
                        )
                    });

                    cx.new(|cx| {
                        let root = base::Root::new(view, window, cx);
                        if niri_blur {
                            root.bg(rgba(0x00000000))
                        } else {
                            root
                        }
                    })
                },
            )
            .expect("Failed to open Ferron Settings");
        });
}
