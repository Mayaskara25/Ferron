use super::*;

#[test]
fn enter_ends_on_its_own_release() {
    let mut chord = recorder::Chord::default();
    chord.press(125, "Super_L", &[]);
    assert!(chord.held.is_none());
    chord.press(28, "Return", &["Super", "Shift"]);
    chord.release(125);
    chord.press(28, "Return", &[]);
    assert!(!chord.finished);
    chord.release(28);
    assert!(chord.finished);
    let (_, key) = chord.held.unwrap();
    assert_eq!(key, "Super+Shift+Return");
    assert_eq!(display_keys(&key), "Super + Shift + Enter");
    assert_eq!(
        service::canonical(&key),
        service::canonical("Shift+Mod+Enter")
    );
}

#[test]
fn hides_hardware_rows_and_shell_commands() {
    let rows=service::parse("binds {\n XF86AudioMute { spawn-sh \"wpctl set-mute\"; }\n Mod+S { spawn \"sh\" \"-c\" \"grim - | wl-copy\"; }\n}\n").unwrap();
    assert!(!visible(&rows[0]));
    assert_eq!(rows[1].title, "Capture Screen");
    assert_eq!(category(&rows[1]), "Screenshots");
}

#[test]
fn plain_enter_and_numpad_enter_are_distinct() {
    for (key, label) in [("Return", "Enter"), ("KP_Enter", "Numpad Enter")] {
        let mut chord = recorder::Chord::default();
        chord.press(28, key, &[]);
        assert_eq!(display_keys(&chord.held.unwrap().1), label);
    }
}

#[test]
#[ignore = "requires ferron on PATH"]
fn reassign_and_restore() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.kdl");
    let original = "// FerronUnassigned\nbinds {\n Mod+T repeat=false { spawn \"alacritty\"; }\n Mod+Q { close-window; }\n}\n";
    std::fs::write(&path, original).unwrap();
    let mut service = Service::test_config(path.clone());
    let rows = service.bindings().unwrap();
    assert!(service.update(&rows[1], "Super+T", false).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    service.update(&rows[1], "Super+T", true).unwrap();
    let rows = service.reload().unwrap();
    assert!(rows[0].keys.is_empty());
    assert_eq!(rows[1].keys, "Super+T");
    service.update(&rows[0], "Super+Return", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        original
            .replace("Mod+T", "Super+Return")
            .replace("Mod+Q", "Super+T")
    );
}
