use insta::assert_snapshot;
use niri_config::Config;
use smithay::backend::input::{InputEvent, InputTime, KeyState};
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity,
};

use super::*;
use crate::tests::client::{LayerConfigureProps, LayerMargin};
use crate::tests::test_input_backend::{TestInputBackend, TestKeyboardKeyEvent};

#[test]
fn simple_top_anchor() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 50");
}

#[test]
fn ferron_shell_layer_enables_background_blur() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Top, "ferron-shell");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 26)),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(1920, 26);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let mapped = f
        .ferron()
        .mapped_layer_surfaces
        .values()
        .find(|mapped| mapped.surface().namespace() == "ferron-shell")
        .unwrap();
    assert_eq!(mapped.rules().background_effect.blur, Some(true));
    assert_eq!(mapped.rules().background_effect.xray, Some(false));
}

#[test]
fn ferron_shell_menu_layer_enables_non_xray_blur() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f
        .client(id)
        .create_layer(None, Layer::Top, "ferron-shell-menu");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Top),
        size: Some((220, 180)),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(220, 180);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let mapped = f
        .ferron()
        .mapped_layer_surfaces
        .values()
        .find(|mapped| mapped.surface().namespace() == "ferron-shell-menu")
        .unwrap();
    assert_eq!(mapped.rules().background_effect.blur, Some(true));
    assert_eq!(mapped.rules().background_effect.xray, Some(false));
}

#[test]
fn ferron_dock_layer_enables_non_xray_blur() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Top, "ferron-dock");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Bottom),
        size: Some((400, 116)),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(400, 116);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let mapped = f
        .ferron()
        .mapped_layer_surfaces
        .values()
        .find(|mapped| mapped.surface().namespace() == "ferron-dock")
        .unwrap();
    assert_eq!(mapped.rules().background_effect.blur, Some(true));
    assert_eq!(mapped.rules().background_effect.xray, Some(false));
}

#[test]
fn margin_overflow() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top | Anchor::Bottom),
        margin: Some(LayerMargin {
            top: i32::MAX,
            right: i32::MAX,
            bottom: i32::MAX,
            left: i32::MAX,
        }),
        exclusive_zone: Some(i32::MAX),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"size: 0 × 0");

    // Add a second one for good measure.
    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top | Anchor::Bottom),
        margin: Some(LayerMargin {
            top: i32::MAX,
            right: i32::MAX,
            bottom: i32::MAX,
            left: i32::MAX,
        }),
        exclusive_zone: Some(i32::MAX),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"size: 0 × 0");
}

#[test]
fn unmap_through_null_buffer() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 50");

    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // No new configure since nothing changed.
    assert_snapshot!(layer.format_recent_configures(), @"");

    // Unmap by attaching a null buffer. This moves the surface back to pre-initial-commit stage.
    layer.attach_null();
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // Configures must be empty because we haven't done an initial commit yet.
    assert_snapshot!(layer.format_recent_configures(), @"");

    // Do the initial commit again.
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 100)),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // This is the new initial configure.
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 100");

    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"");
}

#[test]
fn multiple_commits_before_mapping() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 50");

    // Change something that won't cause a configure.
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // No new configure since the size hasn't changed.
    assert_snapshot!(layer.format_recent_configures(), @"");

    // Change something that will cause a configure.
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 100)),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // Configure with new size.
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 100");

    // Map.
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // No new configure since nothing changed.
    assert_snapshot!(layer.format_recent_configures(), @"");

    // Unmap by attaching a null buffer. This moves the surface back to pre-initial-commit stage.
    layer.attach_null();
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // Configures must be empty because we haven't done an initial commit yet.
    assert_snapshot!(layer.format_recent_configures(), @"");

    // Same configure props as before, but since we unmapped, we should get a new initial
    // configure (that will happen to match the previous configure we had got while mapped).
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 100)),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 100");

    // Change something that won't cause a configure.
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 100)),
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // No new configure since the size hasn't changed.
    assert_snapshot!(layer.format_recent_configures(), @"");

    // Change something that will cause a configure.
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    let layer = f.client(id).layer(&surface);
    // Configure with new size.
    assert_snapshot!(layer.format_recent_configures(), @"size: 1920 × 50");
}

#[test]
fn keyboard_interactivity_none_then_on_demand() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Overlay, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        size: Some((100, 100)),
        kb_interactivity: Some(KeyboardInteractivity::None),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    // Start with None; switch to OnDemand immediately after mapping.
    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();

    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();

    f.double_roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"");
}

#[test]
fn keyboard_interactivity_on_demand_to_none_then_on_demand() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Overlay, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        size: Some((100, 100)),
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"
    enter: []
    modifiers: depressed=0, latched=0, locked=0, group=0
    ");

    // Set to None and back to OnDemand within one compositor event loop iteration.
    let layer = f.client(id).layer(&surface);
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::None),
        ..Default::default()
    });
    layer.commit();
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"leave");
}

#[test]
fn keyboard_interactivity_exclusive_to_on_demand() {
    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let layer = f.client(id).create_layer(None, Layer::Overlay, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        size: Some((100, 100)),
        kb_interactivity: Some(KeyboardInteractivity::Exclusive),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"
    enter: []
    modifiers: depressed=0, latched=0, locked=0, group=0
    ");

    let layer = f.client(id).layer(&surface);
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"leave");
}

#[test]
fn focus_on_type_in_overview() {
    let config = r#"
    input {
        keyboard {
            xkb {
                layout "us,ru"
                options "grp:lalt_toggle"
            }
        }
    }

    layer-rule {
        focus-on-type-in-overview true
    }
    "#;
    let config = Config::parse_mem(config).unwrap();
    let mut f = Fixture::with_config(config);
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    // Open the overview.
    f.ferron().layout.toggle_overview();

    // Spawn a None->OnDemand layer surface (no automatic keyboard focus).
    let layer = f.client(id).create_layer(None, Layer::Overlay, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        size: Some((100, 100)),
        kb_interactivity: Some(KeyboardInteractivity::None),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);

    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();

    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();

    f.double_roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"");

    let event = |f: &mut Fixture, key: &str, down: bool| {
        let state = f.niri_state();

        let keyboard = state.ferron.seat.get_keyboard().unwrap();
        let code = keyboard.with_xkb_state(state, |xkb| {
            let xkb = xkb.xkb().lock().unwrap();
            let keymap = unsafe { xkb.keymap() };
            keymap.key_by_name(key).expect("unknown key")
        });

        let key_state = if down {
            KeyState::Pressed
        } else {
            KeyState::Released
        };

        state.process_input_event(InputEvent::<TestInputBackend>::Keyboard {
            event: TestKeyboardKeyEvent {
                time: InputTime::from_micros(0),
                code,
                state: key_state,
                count: 1, // ferron doesn't use this
            },
        });
    };

    // Hardcoded overview binds don't put focus on the layer surface.
    event(&mut f, "LEFT", true);
    event(&mut f, "LEFT", false);
    f.roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"");

    // Other non-typing keys don't put focus on the layer surface.
    event(&mut f, "BKSP", true);
    event(&mut f, "BKSP", false);
    f.roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"");

    // Typing keys do.
    event(&mut f, "LatQ", true);
    event(&mut f, "LatQ", false);
    f.roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"
    enter: []
    modifiers: depressed=0, latched=0, locked=0, group=0
    key pressed: 16
    key released: 16
    ");

    // Drop keyboard focus.
    let layer = f.client(id).layer(&surface);
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::None),
        ..Default::default()
    });
    layer.commit();
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);
    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"leave");

    // Hit Shift first. By itself, it shouldn't focus the surface, but the letter should,
    // with correct modifiers.
    event(&mut f, "LFSH", true);
    event(&mut f, "LatQ", true);
    event(&mut f, "LatQ", false);
    event(&mut f, "LFSH", false);
    f.roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"
    enter: [42]
    modifiers: depressed=1, latched=0, locked=0, group=0
    key pressed: 16
    key released: 16
    key released: 42
    modifiers: depressed=0, latched=0, locked=0, group=0
    ");

    // Drop keyboard focus.
    let layer = f.client(id).layer(&surface);
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::None),
        ..Default::default()
    });
    layer.commit();
    layer.set_configure_props(LayerConfigureProps {
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.double_roundtrip(id);
    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"leave");

    // Switch layout and try with a non-ASCII typing character.
    event(&mut f, "LALT", true);
    event(&mut f, "LALT", false);
    event(&mut f, "LatQ", true);
    event(&mut f, "LatQ", false);
    f.roundtrip(id);

    assert_snapshot!(f.client(id).state.format_recent_keyboard_events(&surface), @"
    enter: []
    modifiers: depressed=0, latched=0, locked=0, group=1
    key pressed: 16
    key released: 16
    ");
}

#[test]
fn dock_autohide_resizes_tiled_and_floating_windows_to_bottom() {
    use niri_ipc::PositionChange;

    let mut f = Fixture::new();
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    // Top bar reserving 28px at the top edge.
    let topbar = f.client(id).create_layer(None, Layer::Top, "ferron-shell");
    let topbar_surface = topbar.surface.clone();
    topbar.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 28)),
        exclusive_zone: Some(28),
        ..Default::default()
    });
    topbar.commit();
    f.roundtrip(id);
    let topbar = f.client(id).layer(&topbar_surface);
    topbar.attach_new_buffer();
    topbar.set_size(1920, 28);
    topbar.ack_last_and_commit();
    f.double_roundtrip(id);

    // Dock in always-visible mode reserving 72px at the bottom edge.
    let dock = f.client(id).create_layer(None, Layer::Top, "ferron-dock");
    let dock_surface = dock.surface.clone();
    dock.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Bottom),
        size: Some((372, 124)),
        exclusive_zone: Some(72),
        ..Default::default()
    });
    dock.commit();
    f.roundtrip(id);
    let dock = f.client(id).layer(&dock_surface);
    dock.attach_new_buffer();
    dock.set_size(372, 124);
    dock.ack_last_and_commit();
    f.double_roundtrip(id);

    // 1. Open a floating window filling the full working height above the dock (980px).
    let float_full = f.client(id).create_window();
    let float_full_surface = float_full.surface.clone();
    float_full.commit();
    f.roundtrip(id);
    let float_full = f.client(id).window(&float_full_surface);
    float_full.attach_new_buffer();
    float_full.set_size(900, 980);
    float_full.ack_last_and_commit();
    f.double_roundtrip(id);
    // Ensure it sits flush with the top of the working area (y=28) so its bottom is at 1008.
    f.ferron().layout.move_floating_window(
        None,
        PositionChange::SetFixed(100.),
        PositionChange::SetFixed(0.),
        false,
    );
    f.double_roundtrip(id);

    // 2. Open a small centered floating dialog (not touching the dock).
    let float_small = f.client(id).create_window();
    let float_small_surface = float_small.surface.clone();
    float_small.commit();
    f.roundtrip(id);
    let float_small = f.client(id).window(&float_small_surface);
    float_small.attach_new_buffer();
    float_small.set_size(400, 300);
    float_small.ack_last_and_commit();
    f.double_roundtrip(id);

    // 3. Open a tiled window on the same workspace.
    let tiled = f.client(id).create_window();
    let tiled_surface = tiled.surface.clone();
    tiled.commit();
    f.roundtrip(id);
    let tiled = f.client(id).window(&tiled_surface);
    tiled.attach_new_buffer();
    tiled.set_size(800, 900);
    tiled.ack_last_and_commit();
    f.double_roundtrip(id);
    f.ferron().layout.toggle_window_floating(None);
    f.double_roundtrip(id);

    let tiled_before_h = f
        .client(id)
        .window(&tiled_surface)
        .recent_configures()
        .last()
        .unwrap()
        .size
        .1;
    let tiled = f.client(id).window(&tiled_surface);
    tiled.attach_new_buffer();
    tiled.set_size(900, tiled_before_h.max(1) as u16);
    tiled.ack_last_and_commit();
    f.double_roundtrip(id);

    // Clear configure queues before toggling dock auto-hide.
    let _ = f
        .client(id)
        .window(&float_full_surface)
        .format_recent_configures();
    let _ = f
        .client(id)
        .window(&float_small_surface)
        .format_recent_configures();
    let _ = f
        .client(id)
        .window(&tiled_surface)
        .format_recent_configures();

    // Switch dock from always-visible to auto-hide (exclusive_zone: 72 -> -1).
    let dock = f.client(id).layer(&dock_surface);
    dock.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Bottom | Anchor::Left | Anchor::Right),
        size: Some((0, 2)),
        exclusive_zone: Some(-1),
        ..Default::default()
    });
    dock.attach_new_buffer();
    dock.set_size(1920, 2);
    dock.commit();
    f.double_roundtrip(id);

    // Tiled window should grow by 72px to reach the bottom of the screen.
    let tiled_after_h = f
        .client(id)
        .window(&tiled_surface)
        .recent_configures()
        .last()
        .expect("tiled window should receive configure when dock switches to auto-hide")
        .size
        .1;
    assert_eq!(tiled_after_h, tiled_before_h + 72);

    // Full-height floating window sitting above the dock should also grow by 72px.
    let float_full_after_h = f
        .client(id)
        .window(&float_full_surface)
        .recent_configures()
        .last()
        .expect("bottom-aligned floating window should resize when dock switches to auto-hide")
        .size
        .1;
    assert_eq!(float_full_after_h, 980 + 72);

    // Small dialog not touching the dock should keep its height.
    let small_configures: Vec<_> = f
        .client(id)
        .window(&float_small_surface)
        .recent_configures()
        .cloned()
        .collect();
    assert!(
        small_configures
            .iter()
            .all(|c| c.size.1 == 0 || c.size.1 == 300),
        "small floating dialog not touching the dock should keep its height: {small_configures:?}"
    );

    let float_full = f.client(id).window(&float_full_surface);
    float_full.attach_new_buffer();
    float_full.set_size(900, float_full_after_h as u16);
    float_full.ack_last_and_commit();
    f.double_roundtrip(id);

    // Switching back from auto-hide to always-visible shrinks the window back above the dock.
    let _ = f
        .client(id)
        .window(&float_full_surface)
        .format_recent_configures();
    let dock = f.client(id).layer(&dock_surface);
    dock.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Bottom),
        size: Some((372, 124)),
        exclusive_zone: Some(72),
        ..Default::default()
    });
    dock.attach_new_buffer();
    dock.set_size(372, 124);
    dock.commit();
    f.double_roundtrip(id);

    let float_full_restored_h = f
        .client(id)
        .window(&float_full_surface)
        .recent_configures()
        .last()
        .expect("floating window should shrink back when always-visible dock returns")
        .size
        .1;
    assert_eq!(float_full_restored_h, 980);
}
