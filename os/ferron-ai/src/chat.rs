//! Session-only command chat. Replies describe observable desktop state.
use crate::{
    desktop_commands::{self, CommandKind},
    preview,
};
use ferron_ai::{Action, Desktop, Ferron, Mode, Result, Target, dispatch};
use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

const HELP: &str = "Try: Open Firefox · What apps are open? · Minimize it · Restore it · Make it fullscreen · Float this window. Try “tile all windows”, “float all windows”, “left left”, “right twice” or “scan Brave and explain”. Ask questions directly or say “Search the web for Rust tutorials”. Type forget to clear memory or exit to leave.";
const EXECUTE: Mode = Mode::Execute {
    confirmed_close: None,
};

#[derive(Default)]
struct Chat {
    name: Option<String>,
    last: Option<u64>,
    pending_scan: Option<((crate::config::Config, bool), String)>,
    conversation: crate::conversation::Conversation,
}

fn app_label(w: &Target) -> &str {
    w.app_id.as_deref().unwrap_or("Unknown app")
}
fn matches_app(app: &str, w: &Target) -> bool {
    let id = app.trim_end_matches(".desktop");
    let alias = match id {
        "org.mozilla.firefox" => "firefox",
        "vscode" => "code",
        "rustyfiles" => "com.rustyfiles.linux",
        "ferron-settings-cpui" => "ferron-settings",
        _ => id,
    };
    w.app_id
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case(id) || v.eq_ignore_ascii_case(alias))
}

fn named_focus(name: &str, windows: &[Target]) -> Result<Action> {
    window_id(name, windows, false).map(|id| Action::Focus { id })
}
fn window_id(name: &str, windows: &[Target], scan: bool) -> Result<u64> {
    let name = match name {
        "brave" => "brave-browser",
        "chrome" => "google-chrome",
        "vs code" | "visual studio code" => "vscode",
        other => other,
    };
    let id = name.trim_start_matches('#').parse::<u64>().ok();
    let ids: Vec<_> = windows
        .iter()
        .filter(|w| Some(w.id) == id || matches_app(name, w))
        .map(|w| w.id)
        .collect();
    match ids.as_slice() {
        [id] => Ok(*id),
        [] => Err("No matching window. Ask “What apps are open?” to see window IDs.".into()),
        _ => Err(format!(
            "Which window? {}",
            ids.iter()
                .map(|id| if scan {
                    format!("scan #{id} and explain")
                } else {
                    format!("focus #{id}")
                })
                .collect::<Vec<_>>()
                .join(" or ")
        )),
    }
}

fn follow_up(text: &str, last: Option<u64>) -> Result<Option<Action>> {
    let command = match text {
        "make it fullscreen" | "make it full screen" => "fullscreen it",
        "restore it" | "focus it" | "bring it back" => {
            return last
                .map(|id| Some(Action::Focus { id }))
                .ok_or("Which window? Open an app first.".into());
        }
        "exit fullscreen for it" => {
            return last
                .map(|id| Some(Action::Fullscreen { id, enabled: false }))
                .ok_or("Which window? Open an app first.".into());
        }
        other => other,
    };
    if let Some(verb) = command.strip_suffix(" it") {
        let phrase = format!("{verb} this window");
        if preview::window_action(&phrase, 0).is_some() {
            return Ok(preview::window_action(
                &phrase,
                last.ok_or("Which window? Open an app first.")?,
            ));
        }
    }
    Ok(None)
}

fn describe(action: &Action) -> String {
    use Action::*;
    match action {
        Open { app } => format!("open {app}"),
        Focus { id } => format!("focus window {id}"),
        Close { id } => format!("close window {id}"),
        Minimize { id } => format!("minimize window {id}"),
        Maximize { id, enabled } => format!(
            "{} window {id}",
            if *enabled { "maximize" } else { "unmaximize" }
        ),
        Fullscreen { id, enabled } => format!(
            "{} fullscreen for window {id}",
            if *enabled { "enable" } else { "disable" }
        ),
        Floating { id, enabled } => {
            format!("{} window {id}", if *enabled { "float" } else { "tile" })
        }
        Split { left, right } => format!("tile window {left} to the left of window {right}"),
        Volume { percent } => format!("set volume to {percent}%"),
        Brightness { percent } => format!("set brightness to {percent}%"),
    }
}
// Only clear conversational turns may cross the provider boundary.
// Ambiguous commands stay local even when the user phrases them as questions.
fn conversational(cmd: &str) -> bool {
    let words: Vec<_> = cmd
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    // These are technical terms, even though they include command keywords.
    if matches!(
        cmd.trim_end_matches('?'),
        "what is a window manager" | "what is open source" | "what is a desktop environment"
    ) {
        return true;
    }
    if words.iter().any(|w| {
        matches!(
            *w,
            "open"
                | "launch"
                | "start"
                | "close"
                | "quit"
                | "run"
                | "focus"
                | "minimize"
                | "minimise"
                | "restore"
                | "maximize"
                | "maximise"
                | "unmaximize"
                | "fullscreen"
                | "tile"
                | "split"
                | "float"
                | "move"
                | "resize"
                | "switch"
                | "volume"
                | "brightness"
                | "mute"
                | "shutdown"
                | "restart"
                | "delete"
                | "install"
                | "window"
                | "windows"
                | "desktop"
                | "screen"
                | "password"
                | "clipboard"
                | "cancel"
                | "stop"
                | "oen"
                | "pen"
                | "opne"
                | "unlock"
                | "lock"
                | "send"
                | "save"
                | "click"
                | "type"
                | "set"
                | "enable"
                | "disable"
                | "turn"
                | "apps"
        )
    }) {
        return false;
    }
    matches!(
        words.first().copied(),
        Some(
            "what"
                | "what's"
                | "who"
                | "who's"
                | "where"
                | "when"
                | "why"
                | "how"
                | "which"
                | "is"
                | "are"
                | "does"
                | "do"
                | "explain"
                | "tell"
                | "describe"
                | "write"
                | "summarize"
                | "calculate"
                | "solve"
                | "define"
                | "analyze"
                | "analyse"
                | "compare"
                | "translate"
                | "give"
                | "elaborate"
                | "continue"
        )
    ) || [
        "can you explain ",
        "could you explain ",
        "can you tell ",
        "could you tell ",
        "can you write ",
        "please explain ",
        "can you solve ",
        "can you compare ",
        "can you calculate ",
        "help me ",
        "can you help ",
        "could you help ",
        "can you describe ",
        "can you summarize ",
        "can you give ",
        "please tell ",
        "more details",
        "go on",
    ]
    .iter()
    .any(|p| cmd.starts_with(p))
}

impl Chat {
    fn turn(&mut self, d: &mut impl Desktop, text: &str) -> Result<String> {
        // Keep legacy /ask text-only. Stripping it must never turn a question into an action.
        let legacy = text == "/ask" || text.starts_with("/ask ");
        let text = if legacy { text[4..].trim() } else { text };
        if let Some((provider, ocr)) = self.pending_scan.take() {
            if !legacy && matches!(text.trim().to_ascii_lowercase().as_str(), "yes" | "send") {
                return crate::conversation::explain_scan(provider, &ocr);
            }
            if matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "no" | "cancel" | "stop"
            ) {
                return Ok("Scan discarded. Nothing sent.".into());
            }
        }
        if let Some(query) = crate::search::query(text) {
            return crate::search::search(query);
        }
        let normalized = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
            .replace('’', "'");
        let cmd = normalized.trim_end_matches(['.', '!']);
        let greeting = cmd
            .split_once(' ')
            .filter(|(first, _)| {
                matches!(first.trim_end_matches(','), "helo" | "hello" | "hi" | "hey")
            })
            .map_or(cmd, |(_, rest)| rest);
        let plain = greeting.trim_end_matches('?');
        for prefix in ["my name is ", "call me ", "you can call me "] {
            if let Some(name) = plain.strip_prefix(prefix) {
                if name.chars().count() > 64
                    || name.split_whitespace().count() > 5
                    || !name
                        .chars()
                        .all(|c| c.is_alphabetic() || matches!(c, ' ' | '’' | '\'' | '-'))
                    || !name.chars().any(char::is_alphabetic)
                    || name.split_whitespace().any(|s| matches!(s, "and" | "then"))
                {
                    return Ok("What name should I use? Try “Call me Jegan”.".into());
                }
                let name = name
                    .split_whitespace()
                    .map(|word| {
                        let mut chars = word.chars();
                        let first = chars.next().unwrap();
                        format!("{}{}", first.to_uppercase(), chars.as_str())
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                self.name = Some(name.clone());
                return Ok(format!(
                    "Nice to meet you, {name}. I’ll remember your name in this chat."
                ));
            }
        }
        match plain {
            "what is my name"|"whats my name"|"what's my name"|"who am i"|"do you remember my name"|"do you know my name" =>
                return Ok(self.name.as_ref().map_or_else(||"You haven’t told me your name in this chat yet.".into(),|name|format!("Your name is {name}."))),
            "forget my name" => { self.name=None;return Ok("I’ve forgotten your name.".into()); }
            "help" => return Ok(HELP.into()),
            "help me" | "can you help me" | "could you help me" | "can you help" | "please help me" | "i need help" => return Ok("Of course. What would you like to do? I can explain a topic, scan an app, or arrange your windows.".into()),
            "hi" | "hey" | "hello" | "helo" | "hi ferron" | "hello ferron" => {
                if let Some(name)=&self.name{return Ok(format!("Hi, {name}! What can I help you with?"));}
                return Ok("Hi! What can I help you with?".into());
            }
            "how are you" => return Ok("I'm ready to help. What would you like to do?".into()),
            "thanks" | "thank you" => return Ok("You're welcome!".into()),
            "what can you do" | "what can you do for me" | "what are your capabilities" | "how can you help me" | "what can you help me with" =>
                return Ok("I can open apps, list windows, minimize or restore them, and switch between tiled, floating and fullscreen modes. Try “Open Firefox”, then “Minimize it”.".into()),
            "what model are you using" | "which model are you using" => return crate::conversation::description(),
            "who are you" | "whats your name" | "what is your name" | "what's your name" =>
                return Ok("I'm Aether, Ferron's desktop assistant.".into()),
            "how do i open an app" | "how do i open apps" =>
                return Ok("Say “Open” followed by the app name, for example “Open Firefox”.".into()),
            "cancel" | "stop" => return Ok("No action pending.".into()),
            "forget" => {
                self.name = None;
                self.last = None;
                self.conversation = Default::default();
                return Ok("Cleared this session's conversation and window reference.".into());
            }
            "windows"
            | "list windows"
            | "what apps are open"
            | "what applications are running"
            | "what's open"
            | "what windows are open" => {
                let ws = d.windows()?;
                if ws.is_empty() {
                    return Ok("No windows are open.".into());
                }
                return Ok(ws
                    .iter()
                    .map(|w| {
                        format!(
                            "{} #{}{}",
                            app_label(w),
                            w.id,
                            if w.focused {
                                " (focused)"
                            } else if w.minimized {
                                " (minimized)"
                            } else {
                                ""
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", "));
            }
            _ => {}
        }
        if let Some(("pen" | "oen" | "opne", name)) = cmd.split_once(' ') {
            return Ok(format!("Did you mean “open {name}”?"));
        }
        let polite = ["can you ", "could you ", "would you "]
            .iter()
            .find_map(|prefix| cmd.strip_prefix(prefix));
        let phrase = polite.map(|s| s.trim_end_matches('?')).unwrap_or(cmd);
        let phrase = phrase.strip_prefix("please ").unwrap_or(phrase);
        if !legacy && let Some(command) = desktop_commands::parse(phrase) {
            match command {
                CommandKind::Direction { right, steps } => {
                    let (id, message) = desktop_commands::direction(d, right, steps)?;
                    self.last = Some(id);
                    return Ok(message);
                }
                CommandKind::Layout(floating) => return desktop_commands::layout(d, floating),
                CommandKind::Scan(name) => {
                    let ws = d.windows()?;
                    let id = window_id(name, &ws, true)?;
                    if ws.iter().any(|w| w.id == id && w.minimized) {
                        return Err("Restore that window before scanning.".into());
                    }
                    let provider = crate::conversation::current()?;
                    let text = desktop_commands::ocr(id)?;
                    if provider.0.custom {
                        let host = reqwest::Url::parse(&provider.0.endpoint)
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned))
                            .ok_or("Invalid API endpoint.")?;
                        let question = format!(
                            "Send {} characters of OCR text from window #{id} to {} at {host}? Type yes or no.",
                            text.chars().count(),
                            provider.0.model
                        );
                        self.pending_scan = Some((provider, text));
                        return Ok(question);
                    }
                    return crate::conversation::explain_scan(provider, &text);
                }
            }
        }
        if conversational(greeting) {
            return self.conversation.ask(text);
        }
        if legacy {
            return Ok("I kept that local. Type the desktop command directly to use it.".into());
        }
        let phrase = match phrase {
            "make this window full screen" | "make this window fullscreen" => {
                "fullscreen this window"
            }
            "make it fullscreen" | "make it full screen" => "fullscreen it",
            other => other,
        };
        let action = if let Some(a) = follow_up(phrase, self.last)? {
            a
        } else if let Some(name) = phrase.strip_prefix("focus ") {
            named_focus(name, &d.windows()?)?
        } else if let Some(a) = preview::native(d, phrase)? {
            a
        } else {
            if text.contains('?')
                || matches!(
                    cmd.split_whitespace().next(),
                    Some("what" | "why" | "how" | "who" | "when" | "where")
                )
            {
                return Ok("I couldn't identify a desktop action. Type help for examples.".into());
            }
            if !preview::looks_like_command(phrase) {
                return Ok(
                    "I’m not sure what you mean. Ask a question or type help for desktop commands."
                        .into(),
                );
            }
            let proposal = preview::propose(d, text)
                .map_err(|_| "I couldn't match that to a command. Type help for examples.")?;
            return Ok(format!(
                "Preview only. I would {}. Nothing was changed.",
                describe(&proposal)
            ));
        };
        self.last = None;
        if let Action::Open { app } = action {
            let name = d
                .apps()?
                .into_iter()
                .find(|a| a.id == app)
                .ok_or("App is no longer installed.")?
                .name;
            let before = d.windows()?;
            dispatch(d, Action::Open { app: app.clone() }, EXECUTE)?;
            let start = Instant::now();
            loop {
                let ws = d.windows()?;
                let matches: Vec<_> = ws.iter().filter(|w| matches_app(&app, w)).collect();
                let new: Vec<_> = matches
                    .iter()
                    .filter(|w| !before.iter().any(|old| old.id == w.id))
                    .collect();
                if new.len() == 1 {
                    self.last = Some(new[0].id);
                    return Ok(format!("{name} is open."));
                }
                if let Some(w) = matches.iter().find(|w| w.focused) {
                    self.last = Some(w.id);
                    return Ok(format!("{name} is focused."));
                }
                if start.elapsed() >= Duration::from_secs(3) {
                    return Ok(format!(
                        "I requested {name}, but couldn't verify its window."
                    ));
                }
                std::thread::sleep(Duration::from_millis(75));
            }
        }
        let id = match &action {
            Action::Focus { id }
            | Action::Minimize { id }
            | Action::Maximize { id, .. }
            | Action::Fullscreen { id, .. }
            | Action::Floating { id, .. } => *id,
            _ => return Err("That action isn't enabled in chat.".into()),
        };
        let action = dispatch(d, action, EXECUTE)?;
        let start = Instant::now();
        loop {
            let ws = d.windows()?;
            let w = ws
                .iter()
                .find(|w| w.id == id)
                .ok_or("That window is no longer open.")?;
            let name = app_label(w);
            let reply = match action {
                Action::Focus { .. } if w.focused && !w.minimized => {
                    Some(format!("{name} is focused."))
                }
                Action::Minimize { .. } if w.minimized => Some(format!("Minimized {name}.")),
                Action::Floating { enabled, .. } if w.floating == enabled => Some(format!(
                    "{name} is {}.",
                    if enabled { "floating" } else { "tiled" }
                )),
                // Ferron IPC doesn't expose these state flags.
                Action::Maximize { .. } | Action::Fullscreen { .. } => Some(format!(
                    "Sent the request to {} ({name}).",
                    describe(&action)
                )),
                _ => None,
            };
            if let Some(reply) = reply {
                self.last = Some(id);
                return Ok(reply);
            }
            if start.elapsed() >= Duration::from_secs(1) {
                return Ok(format!(
                    "I couldn't verify the request to {}.",
                    describe(&action)
                ));
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

pub fn run() -> io::Result<()> {
    let mut chat = Chat::default();
    let mut desktop = Ferron::default();
    let mut lines = io::stdin().lock().lines();
    println!("Ferron: Hi! Desktop commands run locally. Type help for examples.");
    println!(
        "Ferron: {}",
        crate::conversation::description().unwrap_or_else(|e| e)
    );
    loop {
        print!("You: ");
        io::stdout().flush()?;
        let Some(line) = lines.next() else { break };
        let line = line?;
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        if matches!(
            text.to_ascii_lowercase().as_str(),
            "quit" | "exit" | "/exit"
        ) {
            break;
        }
        let reply = chat.turn(&mut desktop, text).unwrap_or_else(|e| e);
        println!(
            "Ferron: {}",
            reply.replace(|c: char| c.is_control() && c != '\n', " ")
        );
    }
    Ok(())
}

/// One conversation for the Dynamic Island: a JSON string per line in, a JSON string per line out.
pub fn serve() -> io::Result<()> {
    serve_lines(&mut Ferron::default(), io::stdin().lock(), io::stdout())
}

fn serve_lines(d: &mut impl Desktop, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut chat = Chat::default();
    for line in input.lines() {
        let reply = match serde_json::from_str::<String>(&line?) {
            Ok(text) => chat.turn(d, text.trim()).unwrap_or_else(|e| e),
            Err(_) => "Invalid request.".into(),
        };
        let reply = reply.replace(|c: char| c.is_control() && c != '\n', " ");
        writeln!(output, "{}", serde_json::to_string(&reply)?)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_questions_without_sending_commands() {
        for q in [
            "explain rust",
            "what is pyhton",
            "can you help me understand python",
            "what is a window manager?",
            "solve 45 + 26",
            "can you compare rust and c?",
            "what is rust?",
            "can you explain gravity?",
            "tell me more",
        ] {
            assert!(conversational(q));
        }
        for q in [
            "open firefox",
            "can you open firefox?",
            "could you close it",
            "what windows are open?",
            "what is my password?",
            "make it fullscreen",
            "minimize it",
            "what is rust and open firefox",
        ] {
            assert!(!conversational(q));
        }
    }
    #[test]
    fn friendly_local_replies() {
        let mut chat = Chat::default();
        let mut desktop = Ferron::default();
        for (input, expected) in [
            ("Hi!", "Hi!"),
            ("can you help me", "Of course"),
            ("can you help me?", "Of course"),
            ("help me", "Of course"),
            ("please help me?", "Of course"),
            ("random words", "I’m not sure"),
            ("helo what is your name", "I'm Aether"),
            ("how are you?", "I'm ready"),
            ("oen firefox", "Did you mean"),
            ("what can you do?", "I can open apps"),
            ("/ask what can you do", "I can open apps"),
            ("/ask open Firefox", "I kept that local"),
            ("my name is jegan", "Nice to meet you, Jegan."),
            ("what is my name?", "Your name is Jegan."),
            ("whats my name?", "Your name is Jegan."),
            ("hi", "Hi, Jegan!"),
            ("forget", "Cleared"),
            ("what's my name?", "You haven’t"),
        ] {
            assert!(
                chat.turn(&mut desktop, input)
                    .unwrap()
                    .starts_with(expected)
            );
        }
    }
    #[test]
    fn serve_answers_each_line_and_remembers() {
        let input = b"\"call me sam\"\nnot json\n\"who am i?\"\n\"help\"\n";
        let mut output = Vec::new();
        serve_lines(&mut Ferron::default(), &input[..], &mut output).unwrap();
        let replies: Vec<String> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[1], "Invalid request.");
        assert_eq!(replies[2], "Your name is Sam.");
    }
    #[test]
    fn focus_requires_unique_match() {
        let brave = |id| Target {
            id,
            app_id: Some("brave-browser".into()),
            title: None,
            workspace: None,
            focused: false,
            minimized: false,
            floating: false,
            column: None,
        };
        assert_eq!(
            named_focus("brave", &[brave(3)]).unwrap(),
            Action::Focus { id: 3 }
        );
        let windows = [brave(3), brave(48)];
        assert!(named_focus("brave", &windows).is_err());
        assert_eq!(
            named_focus("#48", &windows).unwrap(),
            Action::Focus { id: 48 }
        );
        assert!(named_focus("chrome", &windows).is_err());
    }
    #[test]
    fn pronouns_require_previous_target() {
        assert!(follow_up("minimize it", None).is_err());
        assert_eq!(
            follow_up("make it fullscreen", Some(12)).unwrap(),
            Some(Action::Fullscreen {
                id: 12,
                enabled: true
            })
        );
        assert_eq!(
            follow_up("restore it", Some(12)).unwrap(),
            Some(Action::Focus { id: 12 })
        );
        for s in ["don't minimize it", "close it", "minimize it?", "delete it"] {
            assert_eq!(follow_up(s, Some(12)).unwrap(), None);
        }
    }
}
