//! Explicit chat commands only. Never run model output through this parser.
use ferron_ai::{Desktop, Result, Target};
use ferron_ipc::Action;
use std::{
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq)]
pub enum CommandKind<'a> {
    Direction(bool),
    Layout(bool),
    Scan(&'a str),
}

pub fn parse(phrase: &str) -> Option<CommandKind<'_>> {
    use CommandKind::*;
    let phrase = phrase.trim_end_matches('?');
    match phrase {
        "left" | "move left" | "focus left" | "go left" => return Some(Direction(false)),
        "right" | "move right" | "focus right" | "go right" => return Some(Direction(true)),
        "tile all windows" | "tile every window" | "tilt all windows" | "tilt every window" => {
            return Some(Layout(false));
        }
        "float all windows" | "float every window" => return Some(Layout(true)),
        _ => {}
    }
    if let Some(rest) = phrase.strip_prefix("scan ") {
        let rest = rest.strip_prefix("the ").unwrap_or(rest);
        let name = [
            " and explain",
            " and explain it",
            " and explain that content",
            " and explain the content",
            " and explain this",
        ]
        .iter()
        .find_map(|suffix| rest.strip_suffix(suffix))?;
        return Some(Scan(name.trim_end_matches(" window")));
    }
    let rest = ["switch ", "swicht ", "change ", "make ", "put "]
        .iter()
        .find_map(|prefix| phrase.strip_prefix(prefix))?;
    let mode = ["all windows ", "every window "]
        .iter()
        .find_map(|prefix| rest.strip_prefix(prefix))?;
    let mode = mode
        .strip_prefix("to ")
        .or_else(|| mode.strip_prefix("in "))
        .unwrap_or(mode);
    match mode.strip_suffix(" mode").unwrap_or(mode) {
        "tilt" | "tile" | "tiled" | "tiling" | "tilting" | "titling" => Some(Layout(false)),
        "floating" | "float" => Some(Layout(true)),
        _ => None,
    }
}

fn wait(d: &mut impl Desktop, done: impl Fn(&[Target]) -> bool) -> Result<Vec<Target>> {
    let start = Instant::now();
    loop {
        let ws = d.windows()?;
        if done(&ws) || start.elapsed() > Duration::from_millis(800) {
            return Ok(ws);
        }
        sleep(Duration::from_millis(35));
    }
}

pub fn direction(d: &mut impl Desktop, right: bool) -> Result<(u64, String)> {
    let ws = d.windows()?;
    let current = ws.iter().find(|w| w.focused).ok_or("No focused window.")?;
    if current.floating {
        return Err("Focus a tiled window first, or say “tile all windows”.".into());
    }
    d.send(if right {
        Action::FocusColumnRight {}
    } else {
        Action::FocusColumnLeft {}
    })?;
    let after = wait(d, |ws| ws.iter().any(|w| w.focused && w.id != current.id))?;
    let focus = after
        .iter()
        .find(|w| w.focused)
        .ok_or("No focused window.")?;
    let side = if right { "right" } else { "left" };
    let message = if focus.id == current.id {
        format!("No column to the {side}.")
    } else {
        format!(
            "Focused {} on the {side}.",
            focus.app_id.as_deref().unwrap_or("window")
        )
    };
    Ok((focus.id, message))
}

pub fn layout(d: &mut impl Desktop, floating: bool) -> Result<String> {
    let ws = d.windows()?;
    let targets: Vec<_> = ws.iter().filter(|w| !w.minimized).collect();
    if targets.is_empty() {
        return Err("No unminimized windows.".into());
    }
    for w in &targets {
        if w.floating != floating {
            let id = Some(w.id);
            d.send(if floating {
                Action::MoveWindowToFloating { id }
            } else {
                Action::MoveWindowToTiling { id }
            })?;
        }
    }
    let count = |now: &[Target]| {
        targets
            .iter()
            .filter(|target| {
                now.iter()
                    .any(|w| w.id == target.id && w.floating == floating)
            })
            .count()
    };
    let now = wait(d, |now| count(now) == targets.len())?;
    let mode = if floating { "floating" } else { "tiled" };
    Ok(format!(
        "{} of {} windows are {mode}. Minimized windows were left alone.",
        count(&now),
        targets.len()
    ))
}

pub fn ocr(id: u64) -> Result<String> {
    // Ferron uses the decimal IPC window ID as its ext-foreign-toplevel identifier.
    let mut image = Command::new("timeout")
        .args(["6", "grim", "-T", &id.to_string(), "-t", "ppm", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install grim and coreutils for window capture.")?;
    let output = Command::new("timeout")
        .args([
            "15",
            "tesseract",
            "stdin",
            "stdout",
            "-l",
            "eng",
            "--psm",
            "11",
        ])
        .env("OMP_THREAD_LIMIT", "2")
        .stdin(image.stdout.take().unwrap())
        .output();
    let captured = image.wait().is_ok_and(|s| s.success());
    let output = output.map_err(|_| "Install Tesseract OCR.")?;
    if !captured {
        return Err("Couldn't capture that window. Make sure it is visible and try again.".into());
    }
    if !output.status.success() {
        return Err("OCR failed. Check Tesseract and its English language data.".into());
    }
    let text = String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return Err("No readable text in that window.".into());
    }
    Ok(text.chars().take(4200).collect())
}

#[cfg(test)]
mod tests {
    use super::{CommandKind::*, parse};
    #[test]
    fn exact_desktop_phrases() {
        assert_eq!(parse("swicht every window to tilt"), Some(Layout(false)));
        assert_eq!(
            parse("switch all windows to floating mode"),
            Some(Layout(true))
        );
        assert_eq!(parse("move left"), Some(Direction(false)));
        assert_eq!(parse("right"), Some(Direction(true)));
        assert_eq!(parse("scan the brave and explain"), Some(Scan("brave")));
        assert_eq!(parse("scan #42 and explain it"), Some(Scan("#42")));
        for s in [
            "do not move left",
            "explain tiling",
            "switch all windows to tilt and close",
            "why move right?",
        ] {
            assert_eq!(parse(s), None);
        }
    }
}
