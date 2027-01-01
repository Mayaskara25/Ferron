//! Whole utterances only. No generated text, partial input or shell expressions.
use super::{Chat, Started, window_id};
use ferron_ai::{Desktop, Result};
use ferron_ipc::Action;
use std::{
    env,
    os::unix::net::UnixDatagram,
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

#[derive(Debug, PartialEq)]
pub(super) enum Operation {
    Power(bool),
    Codex,
    List,
    Focus(usize),
    Move(String, usize),
    Open(String, usize),
}

fn number(text: &str) -> Option<usize> {
    let words: Vec<_> = text.trim_start_matches("the ").split_whitespace().collect();
    let n = match words.as_slice() {
        ["monitor" | "screen" | "display", n] | [n, "monitor" | "screen" | "display"] => *n,
        _ => return None,
    };
    match n {
        "first" | "one" | "1st" => Some(1),
        "second" | "two" | "2nd" => Some(2),
        "third" | "three" | "3rd" => Some(3),
        "fourth" | "four" | "4th" => Some(4),
        _ => n.parse().ok(),
    }
}

pub(super) fn defer(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.split_whitespace().any(|s| {
        matches!(
            s.trim_matches([',', '.', '?']),
            "monitor"
                | "display"
                | "screen"
                | "terminal"
                | "codex"
                | "shutdown"
                | "reboot"
                | "restart"
        )
    })
}

pub(super) fn parse(text: &str) -> Option<Operation> {
    use Operation::*;
    let input = text
        .to_ascii_lowercase()
        .replace(',', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let input = input.trim_end_matches(['.', '!', '?']);
    let s = ["can you ", "could you ", "would you "]
        .iter()
        .find_map(|p| input.strip_prefix(p))
        .unwrap_or(input);
    let s = s.strip_prefix("please ").unwrap_or(s);
    let power = s.strip_suffix(" now").unwrap_or(s);
    let power = [
        " my computer",
        " the computer",
        " my pc",
        " the system",
        " my system",
        " ferron",
    ]
    .iter()
    .find_map(|s| power.strip_suffix(s))
    .unwrap_or(power);
    match power {
        "shut down" | "shutdown" | "power off" | "poweroff" => return Some(Power(false)),
        "reboot" | "restart" => return Some(Power(true)),
        _ => {}
    }
    if matches!(
        s,
        "list monitors" | "show monitors" | "list displays" | "what monitors are connected"
    ) {
        return Some(List);
    }
    let normalized = s
        .replace(" and then ", " ")
        .replace(" then ", " ")
        .replace(" and ", " ")
        .replace(" the ", " ");
    let project = [
        "go to terminal ",
        "open terminal ",
        "launch terminal ",
        "in terminal ",
    ]
    .iter()
    .find_map(|p| normalized.strip_prefix(p))
    .unwrap_or(&normalized);
    let project = project
        .replace("go to folder ", "go to ")
        .replace("go to directory ", "go to ")
        .replace("in terminal ", "");
    if matches!(
        project.as_str(),
        "go to aether type codex"
            | "go to aether run codex"
            | "cd aether run codex"
            | "cd aether type codex"
            | "run codex in aether"
            | "open codex in aether"
            | "start codex in aether"
            | "run codex in ~/aether"
            | "open codex in ~/aether"
    ) {
        return Some(Codex);
    }
    for prefix in ["go to ", "switch to ", "focus ", "open ", "show ", ""] {
        if let Some(n) = s.strip_prefix(prefix).and_then(number) {
            return Some(Focus(n));
        }
    }
    for (prefix, opening) in [
        ("move ", false),
        ("send ", false),
        ("open ", true),
        ("launch ", true),
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            for sep in [" on ", " to ", " in "] {
                if let Some((app, dest)) = rest.rsplit_once(sep)
                    && let Some(n) = number(dest)
                {
                    return Some(if opening {
                        Open(app.into(), n)
                    } else {
                        Move(app.into(), n)
                    });
                }
            }
        }
    }
    None
}

fn request_power(reboot: bool) -> Result<String> {
    let socket = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or("No desktop session.")?)
        .join("ferron-island.sock");
    let msg: &[u8] = if reboot {
        b"confirm-reboot"
    } else {
        b"confirm-shutdown"
    };
    UnixDatagram::unbound()
        .and_then(|s| s.send_to(msg, socket))
        .map_err(|_| "Dynamic Island unavailable. No power action was taken.")?;
    Ok("Confirm in the Dynamic Island within 20 seconds, or press Escape to cancel.".into())
}

fn codex() -> Result<String> {
    let home = PathBuf::from(env::var_os("HOME").ok_or("No home directory.")?);
    let project = home.join("aether");
    let program = home.join(".local/bin/codex");
    if !project.is_dir() || !program.is_file() {
        return Err("I need ~/aether and ~/.local/bin/codex.".into());
    }
    let mut child = Command::new("/usr/bin/alacritty")
        .arg("--working-directory")
        .arg(project)
        .arg("-e")
        .arg(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Couldn't start Alacritty.")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok("Starting Codex in a new terminal at ~/aether.".into())
}

impl Chat {
    pub(super) fn operation(
        &mut self,
        d: &mut impl Desktop,
        op: Operation,
        mut started: Vec<Started>,
    ) -> Result<String> {
        use Operation::*;
        let n = match &op {
            Power(reboot) => return request_power(*reboot),
            Codex => return codex(),
            List => {
                return Ok(d
                    .outputs()?
                    .iter()
                    .enumerate()
                    .map(|(i, name)| format!("{}. {name}", i + 1))
                    .collect::<Vec<_>>()
                    .join(", "));
            }
            Open(_, n) | Move(_, n) | Focus(n) => *n,
        };
        let outputs = d.outputs()?;
        let output = outputs
            .get(n.wrapping_sub(1))
            .ok_or_else(|| format!("Monitor {n} is unavailable. {} connected.", outputs.len()))?
            .clone();
        let id = match op {
            Focus(_) => {
                d.send(Action::FocusMonitor {
                    output: output.clone(),
                })?;
                self.last = None;
                self.recent = None;
                return Ok(format!("Switched to monitor {n} ({output})."));
            }
            Move(name, _) => {
                let ws = d.windows()?;
                match name.as_str() {
                    "it" => {
                        self.find_last(d)?;
                        self.last.ok_or("Which window?")?
                    }
                    "this window" | "the window" | "window" => {
                        ws.iter()
                            .find(|w| w.focused)
                            .ok_or("No focused window.")?
                            .id
                    }
                    _ => window_id(&name, &ws, false)?,
                }
            }
            Open(name, _) => {
                let apps = d.apps()?;
                let parts = crate::live::clauses(&format!("open {name}"));
                let [part] = parts.as_slice() else {
                    return Err("Specify one app.".into());
                };
                let Some(crate::live::Command::Open(app)) = crate::live::parse(&apps, part).filter(
                    |c| matches!(c,crate::live::Command::Open(a) if a.complete && a.tab.is_none()),
                ) else {
                    return Err("Specify an installed app.".into());
                };
                let launch = match started.pop() {
                    Some(s) if s.key == app.id => s,
                    Some(_) => return Err("The launch changed. Please try again.".into()),
                    None => Started::launch(d, &app.id)?,
                };
                launch
                    .wait(d, Duration::from_secs(5))?
                    .ok_or("Couldn't identify the launched window.")?
            }
            _ => unreachable!(),
        };
        d.send(Action::MoveWindowToMonitor {
            id: Some(id),
            output,
        })?;
        self.recent = None;
        self.last = Some(id);
        Ok(format!("Sent window #{id} to monitor {n}."))
    }
}

#[cfg(test)]
mod tests {
    use super::{Operation::*, parse};
    #[test]
    fn only_complete_operations() {
        assert_eq!(parse("open second screen"), Some(Focus(2)));
        assert_eq!(parse("go to monitor 1"), Some(Focus(1)));
        assert_eq!(
            parse("move Brave to monitor 1"),
            Some(Move("brave".into(), 1))
        );
        assert_eq!(
            parse("open VS Code on the second screen"),
            Some(Open("vs code".into(), 2))
        );
        assert_eq!(
            parse("go to terminal go to folder aether in terminal and type codex"),
            Some(Codex)
        );
        assert_eq!(parse("please shut down my computer"), Some(Power(false)));
        assert_eq!(parse("reboot"), Some(Power(true)));
        for s in [
            "don't reboot",
            "explain shutdown",
            "reboot then open Brave",
            "run codex in aether; pwd",
            "open terminal and type anything",
        ] {
            assert_eq!(parse(s), None);
        }
    }
}
