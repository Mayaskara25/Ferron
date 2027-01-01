mod browser;
mod chat;
mod config;
mod conversation;
mod desktop_commands;
mod live;
mod llama;
mod preview;
mod providers;
mod riva;
mod search;
mod voice;
mod voice_config;
use ferron_ai::{Action, Desktop, Ferron, Mode, Result, dispatch};
use serde_json::{Value, json};

const HELP: &str = "ferron-ai windows | apps | chat
ferron-ai [--execute] [--confirm-close ID] ACTION
  ask COMMAND (execution supports exact app launches and focused-window controls)
  open NAME_OR_DESKTOP_ID
  focus|minimize|close ID
  maximize|fullscreen|floating ID on|off
  split LEFT_ID RIGHT_ID
  volume|brightness PERCENT
  json '{\"action\":\"open\",\"app\":\"vscode\"}'
Actions default to preview. Focus restores a minimized window.";

fn number<T: std::str::FromStr>(s: &str) -> Result<T> {
    s.parse().map_err(|_| format!("Invalid number: {s}"))
}
fn parse(args: &[&str]) -> Result<Action> {
    use Action::*;
    Ok(match args {
        ["json", input] => serde_json::from_str(input).map_err(|e| e.to_string())?,
        ["open", app] => Open {
            app: app.to_string(),
        },
        ["close", id] => Close { id: number(id)? },
        ["focus", id] => Focus { id: number(id)? },
        ["minimize", id] => Minimize { id: number(id)? },
        ["volume", p] => Volume {
            percent: number(p)?,
        },
        ["brightness", p] => Brightness {
            percent: number(p)?,
        },
        ["split", l, r] => Split {
            left: number(l)?,
            right: number(r)?,
        },
        [cmd, id, state @ ("on" | "off")] => {
            let id = number(id)?;
            let enabled = *state == "on";
            match *cmd {
                "maximize" => Maximize { id, enabled },
                "fullscreen" => Fullscreen { id, enabled },
                "floating" => Floating { id, enabled },
                _ => return Err(HELP.into()),
            }
        }
        _ => return Err(HELP.into()),
    })
}
fn run(args: &[&str]) -> Result<Value> {
    if args == ["test-model"] {
        return conversation::test_model();
    }
    let mut d = Ferron::default();
    let (mode, args) = match args {
        ["windows"] => return Ok(json!(d.windows()?)),
        ["apps"] => return Ok(json!(d.apps()?)),
        ["--execute", "--confirm-close", id, rest @ ..] => (
            Mode::Execute {
                confirmed_close: Some(number(id)?),
            },
            rest,
        ),
        ["--execute", rest @ ..] => (
            Mode::Execute {
                confirmed_close: None,
            },
            rest,
        ),
        _ => (Mode::Preview, args),
    };
    let (action, native) = match args {
        ["ask", words @ ..] => {
            let text = words.join(" ");
            match preview::native(&mut d, &text)? {
                Some(action) => (action, true),
                None if matches!(mode, Mode::Preview) => return preview::ask(&mut d, &text),
                None => return Err(
                    "Unsupported execution phrase. Use ask without --execute for model preview."
                        .into(),
                ),
            }
        }
        _ => (parse(args)?, false),
    };
    let action = dispatch(&mut d, action, mode)?;
    let status = match mode {
        Mode::Preview => "preview",
        Mode::Execute { .. } => "dispatched",
    };
    let mut result = json!({"status":status,"request":action});
    if native {
        result["source"] = json!("native");
    }
    Ok(result)
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["chat"] || args == ["serve"] {
        let result = if args == ["chat"] { chat::run() } else { chat::serve() };
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    if voice::run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        return;
    }
    if args.is_empty() || args == ["--help"] {
        println!("{HELP}");
        return;
    }
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(output) => println!("{output}"),
        Err(error) => {
            eprintln!("{}", json!({"error":error}));
            std::process::exit(1)
        }
    }
}
