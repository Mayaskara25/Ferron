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
    Direction { right: bool, steps: usize },
    Layout(bool),
    Scan(&'a str),
}

fn directions(phrase: &str) -> Option<(bool, usize)> {
    let words: Vec<_> = phrase
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    let words = match words.as_slice() {
        ["move" | "focus" | "go", rest @ ..] => rest,
        other => other,
    };
    let side = |s: &str| match s {
        "left" | "letf" | "lfet" => Some(false),
        "right" | "rigth" | "rgiht" => Some(true),
        _ => None,
    };
    let count = |s: &str| match s {
        "once" | "one" => Some(1),
        "twice" | "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        _ => s.parse::<usize>().ok(),
    };
    let right = side(words.first()?)?;
    let steps = match words {
        [_, n] | [_, n, "times"] if count(n).is_some() => count(n)?,
        _ if words.iter().all(|s| side(s) == Some(right)) => words.len(),
        _ => return None,
    };
    (1..=32).contains(&steps).then_some((right, steps))
}

pub fn parse(phrase: &str) -> Option<CommandKind<'_>> {
    use CommandKind::*;
    let phrase = phrase.trim_end_matches('?');
    if let Some((right, steps)) = directions(phrase) {
        return Some(Direction { right, steps });
    }
    match phrase {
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

pub fn direction(d: &mut impl Desktop, right: bool, steps: usize) -> Result<(u64, String)> {
    let mut ws = d.windows()?;
    let focused = |ws: &[Target]| {
        ws.iter()
            .find(|w| w.focused)
            .cloned()
            .ok_or("No focused window.")
    };
    let mut current = focused(&ws)?;
    if current.floating {
        return Err("Focus a tiled window first, or say “tile all windows”.".into());
    }
    let side = if right { "right" } else { "left" };
    let mut moved = 0;
    for _ in 0..steps {
        if let Some(col) = current.column
            && !ws.iter().any(|w| {
                w.workspace == current.workspace
                    && !w.minimized
                    && !w.floating
                    && w.column
                        .is_some_and(|c| if right { c > col } else { c < col })
            })
            && d.outputs()?.len() < 2
        {
            break;
        }
        d.send(if right {
            Action::FocusColumnOrMonitorRight {}
        } else {
            Action::FocusColumnOrMonitorLeft {}
        })?;
        ws = wait(d, |ws| ws.iter().any(|w| w.focused && w.id != current.id))?;
        let next = focused(&ws)?;
        if next.id == current.id {
            break;
        }
        moved += 1;
        current = next;
        if current.floating {
            break;
        }
    }
    let app = current.app_id.as_deref().unwrap_or("window");
    let message = if moved == 0 {
        format!("No column to the {side}.")
    } else if moved < steps {
        format!("Moved {moved} of {steps} steps {side}. Reached the edge at {app}.")
    } else if moved == 1 {
        format!("Focused {app} on the {side}.")
    } else {
        format!("Moved {moved} columns {side} to {app}.")
    };
    Ok((current.id, message))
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
    fn repeated_directions() {
        for text in [
            "left left",
            "left letf",
            "move left twice",
            "left, left",
            "focus left 2 times",
        ] {
            assert_eq!(
                parse(text),
                Some(Direction {
                    right: false,
                    steps: 2
                })
            );
        }
        assert_eq!(
            parse("right rigth right"),
            Some(Direction {
                right: true,
                steps: 3
            })
        );
        for text in [
            "left then open chrome",
            "not left",
            "left 0",
            "right 33",
            "left right",
            "right now",
        ] {
            assert_eq!(parse(text), None);
        }
    }
    #[test]
    fn exact_desktop_phrases() {
        assert_eq!(parse("swicht every window to tilt"), Some(Layout(false)));
        assert_eq!(
            parse("switch all windows to floating mode"),
            Some(Layout(true))
        );
        assert_eq!(
            parse("move left"),
            Some(Direction {
                right: false,
                steps: 1
            })
        );
        assert_eq!(
            parse("right"),
            Some(Direction {
                right: true,
                steps: 1
            })
        );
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
