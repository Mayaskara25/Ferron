use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use kdl::{KdlDocument, KdlNode};

pub const MIN_GAPS: i32 = 0;
pub const MAX_GAPS: i32 = 24;
pub const MIN_CORNER_RADIUS: i32 = 0;
pub const MAX_CORNER_RADIUS: i32 = 24;
pub const MIN_FOCUS_RING_WIDTH: i32 = 1;
pub const MAX_FOCUS_RING_WIDTH: i32 = 8;
pub const MIN_INACTIVE_OPACITY: i32 = 75;
pub const MAX_INACTIVE_OPACITY: i32 = 100;

const APPEARANCE_FILE_NAME: &str = "appearance.kdl";
const TERMINAL_APP_ID_REGEX: &str =
    r"^(alacritty|foot|kitty|com\.mitchellh\.ghostty|org\.wezfurlong\.wezterm)$";
const WALLPAPER_NAMESPACE_REGEX: &str = "^ferron-wallpaper$";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StylePreset {
    Balanced,
    Translucent,
    Minimal,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterColumn {
    Never,
    OnOverflow,
    Always,
}

impl CenterColumn {
    fn as_kdl(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::OnOverflow => "on-overflow",
            Self::Always => "always",
        }
    }

    fn from_kdl(value: &str) -> Option<Self> {
        match value {
            "never" => Some(Self::Never),
            "on-overflow" => Some(Self::OnOverflow),
            "always" => Some(Self::Always),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultWindowWidth {
    Half,
    TwoThirds,
    Full,
    AppChoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlurStrength {
    Light,
    Medium,
    Heavy,
}

impl BlurStrength {
    fn params(self) -> (i64, f64) {
        match self {
            Self::Light => (2, 2.0),
            Self::Medium => (3, 3.0),
            Self::Heavy => (4, 4.5),
        }
    }

    fn from_params(passes: i64, offset: f64) -> Self {
        if passes <= 2 || offset <= 2.2 {
            Self::Light
        } else if passes >= 4 || offset >= 4.0 {
            Self::Heavy
        } else {
            Self::Medium
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalBackdrop {
    Solid,
    Clear,
    FrostedBlur,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositorAppearance {
    pub center_focused_column: CenterColumn,
    pub center_single_window: bool,
    pub default_window_width: DefaultWindowWidth,
    pub gaps: i32,
    pub corner_radius: i32,
    pub focus_ring: bool,
    pub focus_ring_width: i32,
    pub window_shadows: bool,
    pub transparent_backdrop: bool,
    pub blur_enabled: bool,
    pub blur_strength: BlurStrength,
    pub dim_inactive_windows: bool,
    pub inactive_opacity_percent: i32,
    pub terminal_backdrop: TerminalBackdrop,
    pub animations: bool,
}

impl Default for CompositorAppearance {
    fn default() -> Self {
        Self::preset(StylePreset::Balanced)
    }
}

impl CompositorAppearance {
    pub fn preset(preset: StylePreset) -> Self {
        match preset {
            StylePreset::Balanced | StylePreset::Custom => Self {
                center_focused_column: CenterColumn::Never,
                center_single_window: true,
                default_window_width: DefaultWindowWidth::Full,
                gaps: 16,
                corner_radius: 12,
                focus_ring: true,
                focus_ring_width: 2,
                window_shadows: false,
                transparent_backdrop: true,
                blur_enabled: true,
                blur_strength: BlurStrength::Medium,
                dim_inactive_windows: false,
                inactive_opacity_percent: 90,
                terminal_backdrop: TerminalBackdrop::Clear,
                animations: true,
            },
            StylePreset::Translucent => Self {
                center_focused_column: CenterColumn::Always,
                center_single_window: true,
                default_window_width: DefaultWindowWidth::TwoThirds,
                gaps: 16,
                corner_radius: 14,
                focus_ring: true,
                focus_ring_width: 2,
                window_shadows: true,
                transparent_backdrop: true,
                blur_enabled: true,
                blur_strength: BlurStrength::Medium,
                dim_inactive_windows: true,
                inactive_opacity_percent: 90,
                terminal_backdrop: TerminalBackdrop::Clear,
                animations: true,
            },
            StylePreset::Minimal => Self {
                center_focused_column: CenterColumn::Never,
                center_single_window: false,
                default_window_width: DefaultWindowWidth::Full,
                gaps: 8,
                corner_radius: 6,
                focus_ring: true,
                focus_ring_width: 2,
                window_shadows: false,
                transparent_backdrop: false,
                blur_enabled: false,
                blur_strength: BlurStrength::Light,
                dim_inactive_windows: false,
                inactive_opacity_percent: 100,
                terminal_backdrop: TerminalBackdrop::Solid,
                animations: true,
            },
        }
    }

    pub fn active_preset(&self) -> StylePreset {
        for preset in [
            StylePreset::Balanced,
            StylePreset::Translucent,
            StylePreset::Minimal,
        ] {
            if self.matches_effectively(&Self::preset(preset)) {
                return preset;
            }
        }
        StylePreset::Custom
    }

    fn matches_effectively(&self, other: &Self) -> bool {
        self.center_focused_column == other.center_focused_column
            && self.center_single_window == other.center_single_window
            && self.default_window_width == other.default_window_width
            && self.gaps == other.gaps
            && self.corner_radius == other.corner_radius
            && self.focus_ring == other.focus_ring
            && (!self.focus_ring || self.focus_ring_width == other.focus_ring_width)
            && self.window_shadows == other.window_shadows
            && self.transparent_backdrop == other.transparent_backdrop
            && self.blur_enabled == other.blur_enabled
            && (!self.blur_enabled || self.blur_strength == other.blur_strength)
            && self.dim_inactive_windows == other.dim_inactive_windows
            && (!self.dim_inactive_windows
                || self.inactive_opacity_percent == other.inactive_opacity_percent)
            && self.terminal_backdrop == other.terminal_backdrop
            && self.animations == other.animations
    }

    pub fn normalized(&self) -> Self {
        let mut copy = self.clone();
        copy.gaps = copy.gaps.clamp(MIN_GAPS, MAX_GAPS);
        copy.corner_radius = copy.corner_radius.clamp(MIN_CORNER_RADIUS, MAX_CORNER_RADIUS);
        copy.focus_ring_width = copy
            .focus_ring_width
            .clamp(MIN_FOCUS_RING_WIDTH, MAX_FOCUS_RING_WIDTH);
        copy.inactive_opacity_percent = copy
            .inactive_opacity_percent
            .clamp(MIN_INACTIVE_OPACITY, MAX_INACTIVE_OPACITY);
        copy
    }

    pub fn to_kdl(&self) -> String {
        let cfg = self.normalized();
        let width_line = match cfg.default_window_width {
            DefaultWindowWidth::Half => "default-column-width { proportion 0.5; }",
            DefaultWindowWidth::TwoThirds => "default-column-width { proportion 0.66667; }",
            DefaultWindowWidth::Full => "default-column-width { proportion 1.0; }",
            DefaultWindowWidth::AppChoice => "default-column-width {}",
        };
        let (bg_color, fullscreen_color, wallpaper_backdrop) = if cfg.transparent_backdrop {
            ("transparent", "#00000000", "true")
        } else {
            ("#404040", "#000000", "false")
        };
        let focus_ring_state = if cfg.focus_ring { "on" } else { "off" };
        let shadow_state = if cfg.window_shadows { "on" } else { "off" };
        let (blur_passes, blur_offset) = cfg.blur_strength.params();
        let blur_state = if cfg.blur_enabled { "on" } else { "off" };
        let anim_state = if cfg.animations { "on" } else { "off" };
        let clip_geometry = if cfg.corner_radius > 0 { "true" } else { "false" };
        let (term_draw_bg, term_blur) = match cfg.terminal_backdrop {
            TerminalBackdrop::Solid => ("true", "false"),
            TerminalBackdrop::Clear => ("false", "false"),
            TerminalBackdrop::FrostedBlur => ("false", "true"),
        };

        let mut out = format!(
            "// Managed by Ferron Settings -> Appearance.\n\
             // Changes made in Settings will overwrite this file.\n\
             \n\
             layout {{\n\
                 gaps {gaps}\n\
                 center-focused-column \"{center}\"\n\
                 always-center-single-column {center_single}\n\
                 {width_line}\n\
                 background-color \"{bg_color}\"\n\
                 fullscreen-backdrop-color \"{fullscreen_color}\"\n\
                 focus-ring {{\n\
                     {focus_ring_state}\n\
                     width {focus_ring_width}\n\
                 }}\n\
                 shadow {{\n\
                     {shadow_state}\n\
                 }}\n\
             }}\n\
             \n\
             blur {{\n\
                 {blur_state}\n\
                 passes {blur_passes}\n\
                 offset {blur_offset:.1}\n\
             }}\n\
             \n\
             animations {{\n\
                 {anim_state}\n\
             }}\n\
             \n\
             layer-rule {{\n\
                 match namespace=\"{WALLPAPER_NAMESPACE_REGEX}\"\n\
                 place-within-backdrop {wallpaper_backdrop}\n\
             }}\n\
             \n\
             window-rule {{\n\
                 geometry-corner-radius {radius}\n\
                 clip-to-geometry {clip_geometry}\n\
             }}\n\
             \n\
             window-rule {{\n\
                 match app-id=r#\"{TERMINAL_APP_ID_REGEX}\"#\n\
                 draw-border-with-background {term_draw_bg}\n\
                 background-effect {{\n\
                     blur {term_blur}\n\
                     xray false\n\
                 }}\n\
             }}\n",
            gaps = cfg.gaps,
            center = cfg.center_focused_column.as_kdl(),
            center_single = cfg.center_single_window,
            focus_ring_width = cfg.focus_ring_width,
            radius = cfg.corner_radius,
        );

        if cfg.dim_inactive_windows {
            let opacity = f64::from(cfg.inactive_opacity_percent) / 100.0;
            out.push_str(&format!(
                "\nwindow-rule {{\n\
                     match is-focused=false\n\
                     opacity {opacity:.2}\n\
                 }}\n"
            ));
        }

        out
    }

    pub fn from_kdl(text: &str) -> Result<Self, String> {
        let doc: KdlDocument = text
            .parse()
            .map_err(|err| format!("Could not parse appearance.kdl: {err}"))?;
        let mut cfg = Self::default();
        let mut saw_inactive_dim = false;

        for node in doc.nodes() {
            match node.name().value() {
                "layout" => parse_layout(node, &mut cfg),
                "blur" => parse_blur(node, &mut cfg),
                "animations" => parse_animations(node, &mut cfg),
                "layer-rule" => parse_layer_rule(node, &mut cfg),
                "window-rule" => parse_window_rule(node, &mut cfg, &mut saw_inactive_dim),
                _ => {}
            }
        }

        cfg.dim_inactive_windows = saw_inactive_dim;
        Ok(cfg.normalized())
    }

    pub fn load() -> Result<Self, String> {
        Self::load_from(&appearance_path()?)
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Self::from_kdl(&text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("Could not read {}: {err}", path.display())),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = config_dir()?;
        self.save_in_dir(&dir)
    }

    pub fn save_in_dir(&self, dir: &Path) -> Result<(), String> {
        fs::create_dir_all(dir)
            .map_err(|err| format!("Could not create {}: {err}", dir.display()))?;
        let appearance_file = dir.join(APPEARANCE_FILE_NAME);
        write_atomic(&appearance_file, self.to_kdl().as_bytes())?;

        let main_config = dir.join("config.kdl");
        ensure_include_in_config(&main_config)?;
        Ok(())
    }
}

fn parse_layout(node: &KdlNode, cfg: &mut CompositorAppearance) {
    let Some(children) = node.children() else {
        return;
    };
    for child in children.nodes() {
        match child.name().value() {
            "gaps" => {
                if let Some(v) = first_i64(child) {
                    cfg.gaps = v as i32;
                }
            }
            "center-focused-column" => {
                if let Some(v) = first_str(child).and_then(CenterColumn::from_kdl) {
                    cfg.center_focused_column = v;
                }
            }
            "always-center-single-column" => {
                cfg.center_single_window = first_bool(child).unwrap_or(true);
            }
            "default-column-width" => {
                if let Some(sub) = child.children() {
                    if let Some(prop) = sub.get("proportion").and_then(first_f64) {
                        cfg.default_window_width = if prop < 0.58 {
                            DefaultWindowWidth::Half
                        } else if prop < 0.85 {
                            DefaultWindowWidth::TwoThirds
                        } else {
                            DefaultWindowWidth::Full
                        };
                    } else if sub.nodes().is_empty() {
                        cfg.default_window_width = DefaultWindowWidth::AppChoice;
                    }
                } else {
                    cfg.default_window_width = DefaultWindowWidth::AppChoice;
                }
            }
            "background-color" => {
                if let Some(color) = first_str(child) {
                    cfg.transparent_backdrop = color.eq_ignore_ascii_case("transparent")
                        || color == "#00000000";
                }
            }
            "focus-ring" => {
                if let Some(sub) = child.children() {
                    if sub.get("off").is_some() {
                        cfg.focus_ring = false;
                    } else if sub.get("on").is_some() {
                        cfg.focus_ring = true;
                    }
                    if let Some(width) = sub.get("width").and_then(first_i64) {
                        cfg.focus_ring_width = width as i32;
                    }
                }
            }
            "shadow" => {
                if let Some(sub) = child.children() {
                    if sub.get("on").is_some() {
                        cfg.window_shadows = true;
                    } else if sub.get("off").is_some() {
                        cfg.window_shadows = false;
                    }
                }
            }
            _ => {}
        }
    }
}

fn parse_blur(node: &KdlNode, cfg: &mut CompositorAppearance) {
    let Some(children) = node.children() else {
        return;
    };
    let mut passes = 3;
    let mut offset = 3.0;
    for child in children.nodes() {
        match child.name().value() {
            "off" => cfg.blur_enabled = false,
            "on" => cfg.blur_enabled = true,
            "passes" => {
                if let Some(v) = first_i64(child) {
                    passes = v;
                }
            }
            "offset" => {
                if let Some(v) = first_f64(child) {
                    offset = v;
                }
            }
            _ => {}
        }
    }
    cfg.blur_strength = BlurStrength::from_params(passes, offset);
}

fn parse_animations(node: &KdlNode, cfg: &mut CompositorAppearance) {
    let Some(children) = node.children() else {
        return;
    };
    if children.get("off").is_some() {
        cfg.animations = false;
    } else if children.get("on").is_some() {
        cfg.animations = true;
    }
}

fn parse_layer_rule(node: &KdlNode, cfg: &mut CompositorAppearance) {
    let Some(children) = node.children() else {
        return;
    };
    let is_wallpaper = children.nodes().iter().any(|c| {
        c.name().value() == "match"
            && c.get("namespace")
                .and_then(|e| e.value().as_string())
                .is_some_and(|ns| ns.contains("ferron-wallpaper"))
    });
    if is_wallpaper {
        if let Some(flag) = children.get("place-within-backdrop").and_then(first_bool) {
            cfg.transparent_backdrop = flag;
        }
    }
}

fn parse_window_rule(
    node: &KdlNode,
    cfg: &mut CompositorAppearance,
    saw_inactive_dim: &mut bool,
) {
    let Some(children) = node.children() else {
        return;
    };
    let matches: Vec<&KdlNode> = children
        .nodes()
        .iter()
        .filter(|c| c.name().value() == "match")
        .collect();

    if matches.is_empty() {
        if let Some(radius) = children.get("geometry-corner-radius").and_then(first_i64) {
            cfg.corner_radius = radius as i32;
        }
        return;
    }

    let is_terminal_rule = matches.iter().any(|m| {
        m.get("app-id")
            .and_then(|e| e.value().as_string())
            .is_some_and(|id| id.contains("kitty") || id.contains("alacritty") || id.contains("foot"))
    });
    if is_terminal_rule {
        let draw_bg = children
            .get("draw-border-with-background")
            .and_then(first_bool)
            .unwrap_or(false);
        let blur = children
            .get("background-effect")
            .and_then(|b| b.children())
            .and_then(|b| b.get("blur"))
            .and_then(first_bool)
            .unwrap_or(false);
        cfg.terminal_backdrop = if draw_bg {
            TerminalBackdrop::Solid
        } else if blur {
            TerminalBackdrop::FrostedBlur
        } else {
            TerminalBackdrop::Clear
        };
        return;
    }

    let is_unfocused_rule = matches.iter().any(|m| {
        m.get("is-focused")
            .and_then(|e| e.value().as_bool())
            == Some(false)
    });
    if is_unfocused_rule {
        if let Some(opacity) = children.get("opacity").and_then(first_f64) {
            let pct = (opacity * 100.0).round() as i32;
            if pct < 100 {
                *saw_inactive_dim = true;
                cfg.inactive_opacity_percent = pct;
            }
        }
    }
}

fn first_str(node: &KdlNode) -> Option<&str> {
    node.entries()
        .iter()
        .find(|e| e.name().is_none())
        .and_then(|e| e.value().as_string())
}

fn first_bool(node: &KdlNode) -> Option<bool> {
    node.entries()
        .iter()
        .find(|e| e.name().is_none())
        .and_then(|e| e.value().as_bool())
}

fn first_i64(node: &KdlNode) -> Option<i64> {
    let value = node.entries().iter().find(|e| e.name().is_none())?.value();
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|f| f.round() as i64))
}

fn first_f64(node: &KdlNode) -> Option<f64> {
    let value = node.entries().iter().find(|e| e.name().is_none())?.value();
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|i| i as f64))
}

fn config_dir() -> Result<PathBuf, String> {
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Ok(PathBuf::from(xdg).join("ferron"));
    }
    let home = env::var("HOME").map_err(|_| "Could not determine HOME directory.".to_string())?;
    Ok(PathBuf::from(home).join(".config/ferron"))
}

fn appearance_path() -> Result<PathBuf, String> {
    Ok(config_dir()?.join(APPEARANCE_FILE_NAME))
}

fn ensure_include_in_config(config_path: &Path) -> Result<(), String> {
    let content = match fs::read_to_string(config_path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => {
            return Err(format!(
                "Could not read {}: {err}",
                config_path.display()
            ));
        }
    };

    if has_appearance_include(&content) {
        return Ok(());
    }

    let mut updated = content;
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(
        "\n// Managed by Ferron Settings -> Appearance.\n\
         // Manual overrides placed below this line take precedence.\n\
         include optional=true \"appearance.kdl\"\n",
    );
    write_atomic(config_path, updated.as_bytes())
}

fn has_appearance_include(content: &str) -> bool {
    if let Ok(doc) = content.parse::<KdlDocument>() {
        return doc.nodes().iter().any(|node| {
            node.name().value() == "include"
                && first_str(node).is_some_and(|path| {
                    Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        == Some(APPEARANCE_FILE_NAME)
                })
        });
    }
    content.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.starts_with("//")
            && !trimmed.starts_with("/-")
            && trimmed.starts_with("include")
            && trimmed.contains(APPEARANCE_FILE_NAME)
    })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Invalid config path: {}", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config");
    let temp = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&temp, bytes)
        .map_err(|err| format!("Could not write {}: {err}", temp.display()))?;
    fs::rename(&temp, path).map_err(|err| {
        let _ = fs::remove_file(&temp);
        format!("Could not replace {}: {err}", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_roundtrip_through_kdl() {
        for preset in [
            StylePreset::Balanced,
            StylePreset::Translucent,
            StylePreset::Minimal,
        ] {
            let original = CompositorAppearance::preset(preset);
            let kdl = original.to_kdl();
            let parsed = CompositorAppearance::from_kdl(&kdl).expect("valid generated KDL");
            assert_eq!(parsed.active_preset(), preset);
            assert!(parsed.matches_effectively(&original));
        }
    }

    #[test]
    fn custom_configuration_roundtrips() {
        let custom = CompositorAppearance {
            center_focused_column: CenterColumn::OnOverflow,
            center_single_window: false,
            default_window_width: DefaultWindowWidth::AppChoice,
            gaps: 10,
            corner_radius: 0,
            focus_ring: false,
            focus_ring_width: 4,
            window_shadows: true,
            transparent_backdrop: true,
            blur_enabled: true,
            blur_strength: BlurStrength::Heavy,
            dim_inactive_windows: true,
            inactive_opacity_percent: 85,
            terminal_backdrop: TerminalBackdrop::FrostedBlur,
            animations: false,
        };
        let kdl = custom.to_kdl();
        let parsed = CompositorAppearance::from_kdl(&kdl).expect("valid custom KDL");
        assert_eq!(parsed, custom);
        assert_eq!(parsed.active_preset(), StylePreset::Custom);
    }

    #[test]
    fn save_appends_include_once_to_existing_config() {
        let dir = tempfile::tempdir().unwrap();
        let main_config = dir.path().join("config.kdl");
        fs::write(&main_config, "layout {\n    gaps 16\n}\n").unwrap();

        let cfg = CompositorAppearance::preset(StylePreset::Translucent);
        cfg.save_in_dir(dir.path()).unwrap();
        cfg.save_in_dir(dir.path()).unwrap();

        let updated = fs::read_to_string(&main_config).unwrap();
        assert_eq!(updated.matches("appearance.kdl").count(), 1);

        let loaded = CompositorAppearance::load_from(&dir.path().join(APPEARANCE_FILE_NAME))
            .unwrap();
        assert_eq!(loaded.active_preset(), StylePreset::Translucent);
    }

    #[test]
    fn save_does_not_create_missing_main_config() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = CompositorAppearance::default();
        cfg.save_in_dir(dir.path()).unwrap();

        assert!(dir.path().join(APPEARANCE_FILE_NAME).exists());
        assert!(!dir.path().join("config.kdl").exists());
    }
}
