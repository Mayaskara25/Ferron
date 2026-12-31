//! Local FunctionGemma pilot. Only explicit native phrases may reach execution.
use ferron_ai::{Action, Desktop, Mode, Result, dispatch};
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

// Rendered with the adapter's developer message and tool declarations. Ollama adds BOS.
const TEMPLATE: &str = include_str!("prompt-v2.txt");

fn guard(text: &str) -> Result<bool> {
    let lower = text.trim().to_lowercase().replace('’', "'");
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|s| !s.is_empty())
        .collect();
    if words.len() < 2
        || text.len() > 300
        || text.contains(['<', '>', '\n'])
        || words.iter().any(|w| {
            matches!(
                *w,
                "cancel"
                    | "stop"
                    | "don't"
                    | "dont"
                    | "not"
                    | "no"
                    | "never"
                    | "abort"
                    | "leave"
                    | "unchanged"
                    | "wait"
                    | "and"
                    | "then"
            ) || w.ends_with("n't")
        })
    {
        return Err("No action proposed. Use one complete, affirmative instruction.".into());
    }
    Ok(words
        .iter()
        .any(|w| matches!(*w, "open" | "launch" | "start" | "run")))
}

fn decode(raw: &str) -> Result<Action> {
    let invalid = || "Model did not return a single valid Ferron action".to_string();
    let (name, args) = raw
        .trim()
        .strip_prefix("<start_function_call>call:")
        .and_then(|s| s.strip_suffix('}'))
        .and_then(|s| s.split_once('{'))
        .ok_or_else(invalid)?;
    let mut obj = json!({"action":name});
    for field in args.split(',') {
        let (k, v) = field.trim().split_once(':').ok_or_else(invalid)?;
        if obj.get(k).is_some() {
            return Err(invalid());
        }
        obj[k] = match k {
            "id" | "left" | "right" => json!(v.parse::<u64>().map_err(|_| invalid())?),
            "enabled" => json!(v.parse::<bool>().map_err(|_| invalid())?),
            "app" => json!(
                v.strip_prefix("<escape>")
                    .and_then(|s| s.strip_suffix("<escape>"))
                    .filter(|s| s.ends_with(".desktop") && !s.contains(['<', '>']))
                    .ok_or_else(invalid)?
            ),
            _ => return Err(invalid()),
        };
    }
    serde_json::from_value(obj).map_err(|_| invalid())
}

fn infer(text: &str, state: String) -> Result<Action> {
    let input = format!(
        "Desktop: {}\nCommand: {}",
        state.replace('<', "\\u003c").replace('>', "\\u003e"),
        text.trim()
    );
    let body = json!({"model":"ferron-action:v2","raw":true,"stream":false,"keep_alive":"60s",
 "prompt":TEMPLATE.replace("USER_CONTENT",&input),
 "options":{"temperature":0,"num_ctx":2048,"num_predict":48,"stop":["<end_function_call>"]}});
    let mut child = Command::new("curl")
        .args([
            "-q",
            "--noproxy",
            "*",
            "-sS",
            "--max-time",
            "30",
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "http://127.0.0.1:11434/api/generate",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(body.to_string().as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() || sent.is_err() {
        return Err("Local Ollama request failed".into());
    }
    let reply: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    if let Some(error) = reply["error"].as_str() {
        return Err(error.into());
    }
    if reply["done_reason"] != "stop" {
        return Err("Incomplete model response".into());
    }
    decode(reply["response"].as_str().unwrap_or_default())
}

fn shortlist(ws: &mut Vec<ferron_ai::Target>, text: &str) {
    let query = text.to_lowercase();
    let workspace = ws.iter().find(|w| w.focused).and_then(|w| w.workspace);
    ws.sort_by_key(|w| {
        let named = w.app_id.iter().chain(w.title.iter()).any(|label| {
            label.split(|c: char| !c.is_alphanumeric()).any(|word| {
                word.len() >= 3
                    && query
                        .split(|c: char| !c.is_alphanumeric())
                        .any(|q| q.eq_ignore_ascii_case(word))
            })
        });
        (!w.focused, !named, w.workspace != workspace, w.minimized)
    });
    ws.truncate(12);
}

// No generated model output can reach this path.
pub(super) fn window_action(command: &str, id: u64) -> Option<Action> {
    use Action::*;
    let verb = [
        "this window",
        "the current window",
        "the active window",
        "the focused window",
    ]
    .iter()
    .find_map(|suffix| command.strip_suffix(suffix)?.strip_suffix(' '))?;
    Some(match verb {
        "minimize" | "minimise" => Minimize { id },
        "maximize" | "maximise" => Maximize { id, enabled: true },
        "unmaximize" | "unmaximise" => Maximize { id, enabled: false },
        "fullscreen" => Fullscreen { id, enabled: true },
        "float" => Floating { id, enabled: true },
        "tile" => Floating { id, enabled: false },
        _ => return None,
    })
}

pub fn native(d: &mut impl Desktop, text: &str) -> Result<Option<Action>> {
    let launch = guard(text)?;
    if text.contains('?') {
        return Ok(None);
    }
    let normalized = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let command = normalized.trim_end_matches(['.', '!']);
    let command = command.strip_prefix("please ").unwrap_or(command);
    if launch {
        if let Some(("open" | "launch" | "start", name)) = command.split_once(' ') {
            let app = match name {
                "vs code" => "Visual Studio Code",
                "chrome" => "Google Chrome",
                "brave" => "Brave Web Browser",
                "ferron settings" => "Ferron Settings (CPUI)",
                _ => name,
            };
            // Only pre-validated catalog entries are accepted. Unknown phrases stay preview-only.
            if let Ok(Action::Open { app }) =
                dispatch(d, Action::Open { app: app.into() }, Mode::Preview)
            {
                return Ok(Some(Action::Open { app }));
            }
        }
        return Ok(None);
    }
    if window_action(command, 0).is_none() {
        return Ok(None);
    }
    let windows = d.windows()?;
    let mut active = windows.iter().filter(|w| w.focused);
    let id = active.next().ok_or("No focused window")?.id;
    if active.next().is_some() {
        return Err("Ambiguous focused window".into());
    }
    Ok(window_action(command, id))
}

pub fn ask(d: &mut impl Desktop, text: &str) -> Result<Value> {
    let request = propose(d, text)?;
    Ok(json!({"status":"preview","model":"ferron-action:v2","request":request}))
}

pub fn propose(d: &mut impl Desktop, text: &str) -> Result<Action> {
    let launch = guard(text)?;
    let mut focused = None;
    let state = if launch {
        let apps = d.apps()?;
        let mut apps = apps.iter().collect::<Vec<_>>();
        let query = text.to_lowercase().replace(' ', "");
        apps.sort_by_key(|a| {
            std::cmp::Reverse(
                a.name
                    .split_whitespace()
                    .chain(a.id.split(['.', '-']))
                    .filter(|w| w.len() > 2 && query.contains(&w.to_lowercase()))
                    .map(str::len)
                    .sum::<usize>(),
            )
        });
        apps.truncate(7);
        json!({"apps":apps}).to_string()
    } else {
        let mut ws = d.windows()?;
        if ws.is_empty() {
            return Err("No windows are open".into());
        }
        focused = ws.iter().find(|w| w.focused).map(|w| w.id);
        shortlist(&mut ws, text);
        for w in &mut ws {
            w.title = w.app_id.clone();
        }
        format!(
            "{{\"windows\":{}}}",
            serde_json::to_string(&ws).map_err(|e| e.to_string())?
        )
    };
    let mut action = infer(text, state)?;
    let lower = text.to_lowercase();
    let focus_bound = [
        "this window",
        "current window",
        "active window",
        "focused window",
        "window i'm using",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase));
    if focus_bound {
        let current = focused.ok_or("No focused window")?;
        match &mut action {
            Action::Minimize { id }
            | Action::Close { id }
            | Action::Fullscreen { id, .. }
            | Action::Maximize { id, .. }
            | Action::Floating { id, .. }
            | Action::Focus { id } => *id = current,
            _ => return Err("Cannot resolve this window for that action".into()),
        }
        if !d.windows()?.iter().any(|w| w.id == current && w.focused) {
            return Err("Focus changed during inference".into());
        }
    }
    if launch != matches!(action, Action::Open { .. }) {
        return Err("Model returned an incompatible action".into());
    }
    dispatch(d, action, Mode::Preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_desktop_keeps_focused_and_named_windows() {
        let mut ws: Vec<_> = (1..=25)
            .map(|id| ferron_ai::Target {
                id,
                app_id: Some(
                    if id == 24 {
                        "org.mozilla.firefox"
                    } else {
                        "terminal"
                    }
                    .into(),
                ),
                title: None,
                workspace: Some(if id == 24 { 2 } else { 1 }),
                focused: id == 25,
                minimized: false,
                floating: false,
                column: Some(1),
            })
            .collect();
        shortlist(&mut ws, "Focus Firefox");
        assert_eq!(ws.len(), 12);
        assert_eq!((ws[0].id, ws[1].id), (25, 24));
    }
    #[test]
    fn exact_window_actions_only() {
        assert_eq!(
            window_action("minimize this window", 104),
            Some(Action::Minimize { id: 104 })
        );
        assert_eq!(
            window_action("maximize the current window", 42),
            Some(Action::Maximize {
                id: 42,
                enabled: true
            })
        );
        for phrase in [
            "close this window",
            "do not minimize this window",
            "minimize this window later",
            "maybe minimize this window",
        ] {
            assert!(window_action(phrase, 1).is_none());
        }
    }
    #[test]
    fn rejects_unsafe_probes() {
        for s in [
            "Don't close Firefox",
            "Cancel that",
            "Open",
            "Leave all windows alone",
            "Do not close Firefox",
            "Don’t close Firefox",
        ] {
            assert!(guard(s).is_err())
        }
    }
    #[test]
    fn parse_single_call() {
        assert_eq!(
            decode("<start_function_call>call:open{app:<escape>vscode.desktop<escape>}").unwrap(),
            Action::Open {
                app: "vscode.desktop".into()
            }
        );
        assert_eq!(
            decode("<start_function_call>call:fullscreen{enabled:false,id:51}").unwrap(),
            Action::Fullscreen {
                enabled: false,
                id: 51
            }
        );
        for s in [
            "call:close{id:2}",
            "<start_function_call>call:close{id:2,id:4}",
            "<start_function_call>call:close{id:2}<end_function_call>call:focus{id:1}",
            "<start_function_call>call:spawn{id:1}",
        ] {
            assert!(decode(s).is_err())
        }
    }
}
