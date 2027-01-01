//! Understands desktop commands while they are still being typed or spoken.
//! Only exact app names and a few reversible phrases are recognized. No model is involved.
use crate::preview::{looks_like_command, window_action};
use ferron_ai::App;

/// Speech models sometimes write "OpenBrave" at the start of a sentence.
fn unglue(text: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for word in text.split_whitespace() {
        let glued = word.strip_prefix("Open").filter(|rest| start && rest.starts_with(|c: char| c.is_uppercase()));
        match glued {
            Some(name) => out.extend(["Open ", name, " "]),
            None => out.extend([word, " "]),
        }
        start = word.ends_with(['.', '!', '?', ',']);
    }
    out
}

/// Splits "open vscode in tab 2 and then minimize it" into its commands.
/// Returns nothing when the text does not start with a command or takes it back.
pub fn clauses(text: &str) -> Vec<Vec<String>> {
    let lower = unglue(text).to_lowercase().replace('’', "'");
    let mut words: Vec<(&str, bool)> = Vec::new();
    for word in lower.split_whitespace() {
        let clean = word.trim_matches([',', '.', '!', '?', ';', ':', '"', '“', '”']);
        if !clean.is_empty() {
            words.push((clean, word.ends_with([',', '.', '!', '?', ';'])));
        }
    }
    let taken_back = |w: &str| {
        matches!(w, "cancel" | "stop" | "dont" | "not" | "no" | "never" | "abort" | "leave" | "wait" | "unchanged")
            || w.ends_with("n't")
    };
    if text.len() > 300 || text.contains(['<', '>', '\n']) || words.iter().any(|(w, _)| taken_back(w)) {
        return Vec::new();
    }
    let polite = ["hey", "hi", "hello", "ok", "okay", "ferron", "aether", "can", "could", "would", "you", "please", "now", "so"];
    let start = words.iter().take_while(|(w, _)| polite.contains(w)).count();
    let mut words = &words[start..];
    // "Open vscode", a pause, and then "in tab 2".
    let all: Vec<String> = words.iter().map(|(w, _)| (*w).to_owned()).collect();
    if matches!(all.first().map(String::as_str), Some("in" | "on" | "to" | "into")) && tab(&all).is_some() {
        return vec![["move".to_owned(), "it".to_owned()].into_iter().chain(all).collect()];
    }
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut clause: Vec<String> = Vec::new();
    let mut ended = false;
    while let Some(((word, ends), rest)) = words.split_first() {
        let joins = matches!(*word, "and" | "then" | "also" | "please" | "after" | "that");
        let skip = words.iter().take_while(|(w, _)| matches!(*w, "and" | "then" | "also" | "please" | "after" | "that")).count();
        let next = words.get(skip).map(|(w, _)| *w);
        if !clause.is_empty() && (joins || ended) && next.is_none_or(looks_like_command) {
            out.push(std::mem::take(&mut clause));
            words = &words[skip..];
            ended = false;
            continue;
        }
        // "Open vscode open brave" needs no "and".
        if clause.len() >= 2 && matches!(*word, "open" | "launch" | "minimize" | "minimise" | "maximize" | "maximise" | "close") {
            out.push(std::mem::take(&mut clause));
        }
        clause.push((*word).to_owned());
        ended = *ends;
        words = rest;
    }
    if !clause.is_empty() {
        out.push(clause);
    }
    if out.first().is_some_and(|c| looks_like_command(&c[0])) { out } else { Vec::new() }
}

#[derive(Debug, PartialEq)]
pub enum Command {
    Open(Open),
    /// Show a tab, which is a Ferron workspace.
    Tab(u8),
    /// Move "this window" or "it" to a tab.
    Move { it: bool, tab: u8 },
    /// A harmless action on the focused window.
    Window(String),
}

#[derive(Debug, PartialEq)]
pub struct Open {
    pub id: String,
    pub name: String,
    pub tab: Option<u8>,
    /// Another app name could still follow, such as "Wine File" after "Wine".
    pub ambiguous: bool,
    /// Every word was understood.
    pub complete: bool,
}

fn squash(words: &str) -> String {
    words.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '+').collect()
}

fn find<'a>(apps: &'a [App], words: &[String]) -> Option<&'a App> {
    let spoken = squash(&words.concat());
    let name = match spoken.as_str() {
        "" => return None,
        "code" | "vscode" | "vsc" | "visualstudio" => "visualstudiocode",
        "chrome" | "google" | "chromebrowser" | "googlechromebrowser" => "googlechrome",
        "brave" | "bravebrowser" => "bravewebbrowser",
        "firefoxbrowser" => "firefox",
        "settings" | "ferronsettings" | "systemsettings" => "ferronsettingscpui",
        "whatsapp" => "whatsappweb",
        other => other,
    };
    let only = |test: &dyn Fn(&App) -> bool| {
        let mut found = apps.iter().filter(|a| test(a));
        found.next().filter(|_| found.next().is_none())
    };
    only(&|a| squash(&a.name) == name)
        .or_else(|| only(&|a| squash(a.id.trim_end_matches(".desktop")) == spoken))
}

fn tab_number(word: &str) -> Option<u8> {
    let names = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
    match word {
        // Common mishearings right after "tab".
        "to" | "too" => Some(2),
        "for" => Some(4),
        _ => names
            .iter()
            .position(|n| *n == word)
            .map(|i| i as u8 + 1)
            .or_else(|| word.parse().ok().filter(|n| (1..=50).contains(n))),
    }
}

/// Reads "in tab 2", "to the second workspace" or "tab 2".
fn tab(words: &[String]) -> Option<u8> {
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .skip_while(|w| matches!(*w, "in" | "on" | "to" | "at" | "into" | "inside" | "the" | "my"))
        .collect();
    let place = |w: &str| matches!(w, "tab" | "workspace" | "desktop");
    let ordinals = ["first", "second", "third", "fourth", "fifth"];
    match words.as_slice() {
        [p, "number", n] if place(p) => tab_number(n),
        [p, n] if place(p) => tab_number(n),
        [n, p] if place(p) => ordinals.iter().position(|o| o == n).map(|i| i as u8 + 1),
        _ => None,
    }
}

fn open(apps: &[App], words: &[String]) -> Option<Open> {
    if !matches!(words.first()?.as_str(), "open" | "launch" | "start" | "run") {
        return None;
    }
    let skip = words[1..].iter().take_while(|w| matches!(w.as_str(), "up" | "the" | "my" | "a" | "an" | "new")).count();
    let words = &words[1 + skip..];
    let (count, app) = (1..=words.len().min(7)).rev().find_map(|n| Some((n, find(apps, &words[..n])?)))?;
    let rest: Vec<String> = words[count..]
        .iter()
        .filter(|w| !matches!(w.as_str(), "app" | "application" | "browser" | "editor" | "now" | "please"))
        .cloned()
        .collect();
    let said = squash(&words.concat());
    let tab = tab(&rest);
    Some(Open {
        ambiguous: apps.iter().any(|a| a.id != app.id && squash(&a.name).starts_with(&said) && squash(&a.name) != said),
        complete: rest.is_empty() || tab.is_some(),
        tab,
        id: app.id.clone(),
        name: app.name.clone(),
    })
}

pub fn parse(apps: &[App], clause: &[String]) -> Option<Command> {
    let verb = clause.first()?.as_str();
    if matches!(verb, "go" | "switch" | "open" | "show" | "focus" | "take")
        && let Some(tab) = tab(if verb == "take" { clause.get(2..)? } else { &clause[1..] })
    {
        return Some(Command::Tab(tab));
    }
    if matches!(verb, "move" | "send" | "put" | "take" | "bring") {
        let (it, rest) = match clause.get(1).map(String::as_str)? {
            "it" => (true, &clause[2..]),
            "this" | "the" if clause.get(2).is_some_and(|w| w == "window") => (false, &clause[3..]),
            _ => return None,
        };
        return tab(rest).map(|tab| Command::Move { it, tab });
    }
    let phrase = clause.join(" ");
    if window_action(&phrase, 0).is_some() {
        return Some(Command::Window(phrase));
    }
    open(apps, clause).map(Command::Open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<App> {
        [
            ("vscode", "Visual Studio Code"),
            ("org.mozilla.firefox", "Firefox"),
            ("wine", "Wine"),
            ("wine-winefile", "Wine File"),
            ("one.editor", "Editor"),
            ("two.editor", "Editor"),
        ]
        .map(|(id, name)| App { id: format!("{id}.desktop"), name: name.into() })
        .into()
    }
    fn only(text: &str) -> Option<Command> {
        let clauses = clauses(text);
        assert!(clauses.len() < 2, "{clauses:?}");
        parse(&apps(), clauses.first()?)
    }
    fn opened(text: &str) -> Option<(String, Option<u8>, bool, bool)> {
        match only(text)? {
            Command::Open(o) => Some((o.id.replace(".desktop", ""), o.tab, o.ambiguous, o.complete)),
            _ => None,
        }
    }

    #[test]
    fn recognizes_the_app_before_the_sentence_ends() {
        let code = |tab, complete| Some(("vscode".to_owned(), tab, false, complete));
        for text in ["open", "open vs", "Open the", "what is open vscode", "don't open vscode", "open vscode no wait"] {
            assert_eq!(opened(text), None, "{text}");
        }
        for text in ["open vscode", "Open VS Code.", "please open up the V.S. Code", "can you open visual studio code?"] {
            assert_eq!(opened(text), code(None, true), "{text}");
        }
        assert_eq!(opened("open the vscode in"), code(None, false));
        assert_eq!(opened("open the vscode in tab"), code(None, false));
        for text in ["open the vscode in tab 2", "Open VSCode in tab two.", "launch code on the second workspace", "open vscode in tab to"] {
            assert_eq!(opened(text), code(Some(2), true), "{text}");
        }
    }

    #[test]
    fn waits_when_a_longer_name_is_possible() {
        assert_eq!(opened("open wine"), Some(("wine".into(), None, true, true)));
        assert_eq!(opened("open wine file"), Some(("wine-winefile".into(), None, false, true)));
        assert_eq!(opened("open wine in tab 3"), Some(("wine".into(), Some(3), false, true)));
        assert_eq!(opened("open editor"), None);
    }

    #[test]
    fn splits_commands_but_not_names() {
        let joined = |text| clauses(text).iter().map(|c| c.join(" ")).collect::<Vec<_>>();
        assert_eq!(
            joined("Open VS Code in tab 2, and then open Firefox. Minimize this window"),
            ["open vs code in tab 2", "open firefox", "minimize this window"]
        );
        assert_eq!(joined("open vscode and"), ["open vscode"]);
        assert_eq!(joined("OpenVSCode. OpenBrave."), ["open vscode", "open brave"]);
        assert_eq!(joined("open OpenOffice"), ["open openoffice"]);
        assert_eq!(
            joined("open vscode open brave minimize this window"),
            ["open vscode", "open brave", "minimize this window"]
        );
        assert_eq!(joined("open salt and pepper"), ["open salt and pepper"]);
        assert!(joined("explain rust and open firefox").is_empty());
    }

    #[test]
    fn understands_tabs_and_window_actions() {
        assert_eq!(only("go to tab 3"), Some(Command::Tab(3)));
        assert_eq!(only("open tab 2"), Some(Command::Tab(2)));
        assert_eq!(only("move this window to tab 2"), Some(Command::Move { it: false, tab: 2 }));
        assert_eq!(only("send it to workspace four"), Some(Command::Move { it: true, tab: 4 }));
        assert_eq!(only("maximize this window"), Some(Command::Window("maximize this window".into())));
        for text in ["close this window", "go to tab", "go to tab 900", "move left"] {
            assert_eq!(only(text), None);
        }
    }
}
