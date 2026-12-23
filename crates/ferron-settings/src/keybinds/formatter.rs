pub fn describe(action: &str, args: &[String]) -> String {
    if matches!(action, "spawn" | "spawn-sh") {
        let command = args.join(" ");
        return match command.as_str() {
            s if s.contains("--launcher") => "Open Launcher",
            s if s.contains("--lock") => "Lock the Screen",
            s if s.contains("grim") && s.contains("slurp") => "Capture Selected Area",
            s if s.contains("grim") => "Capture Screen",
            s if s.contains("wpctl set-volume") && s.contains("0.1+") => "Volume Up",
            s if s.contains("wpctl set-volume") => "Volume Down",
            s if s.contains("SOURCE") => "Mute Microphone",
            s if s.contains("set-mute") => "Mute Audio",
            s if s.contains("brightnessctl") && s.contains("+10") => "Increase Brightness",
            s if s.contains("brightnessctl") => "Decrease Brightness",
            s if s.contains("playerctl") => "Media Playback",
            _ => "Run Custom Command",
        }
        .into();
    }
    let title = action
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();

            match chars.next() {
                Some(first) => {
                    format!("{}{}", first.to_uppercase(), chars.as_str())
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    if args.is_empty() {
        title
    } else {
        format!("{title} {}", args.join(" "))
    }
}

pub fn display_keys(keys: &str) -> String {
    if keys.is_empty() {
        return "Unassigned".into();
    }
    keys.split('+')
        .map(|key| match key.trim() {
            "Mod" => "Super",
            "Return" => "Enter",
            "KP_Enter" => "Numpad Enter",
            key => key,
        })
        .collect::<Vec<_>>()
        .join(" + ")
}
