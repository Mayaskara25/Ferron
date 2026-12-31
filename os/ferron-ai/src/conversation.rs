//! Text-only API conversation. This module has no desktop or action interface.
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};

pub fn configured() -> bool {
    ["FERRON_CHAT_URL", "FERRON_CHAT_MODEL"]
        .iter()
        .all(|k| env::var(k).is_ok_and(|v| !v.trim().is_empty()))
}

#[derive(Default)]
pub struct Conversation {
    history: Vec<(String, String)>,
}

impl Conversation {
    fn payload(&self, model: &str, question: &str) -> Value {
        let mut messages = vec![
            json!({"role":"system","content":"You are Ferron's conversation assistant. Answer clearly and concisely. You cannot see or control the computer. Never claim you performed an action."}),
        ];
        for (user, answer) in &self.history {
            messages.push(json!({"role":"user","content":user}));
            messages.push(json!({"role":"assistant","content":answer}));
        }
        messages.push(json!({"role":"user","content":question}));
        json!({"model":model,"messages":messages,"stream":false})
    }

    pub fn ask(&mut self, question: &str) -> Result<String, String> {
        if question.is_empty() || question.len() > 8000 {
            return Err("Please keep your question under 8,000 bytes.".into());
        }
        if !configured() {
            return Ok("I can help with Ferron and desktop commands offline. I need a connected chat provider for that question.".into());
        }
        let endpoint = env::var("FERRON_CHAT_URL").map_err(|_| "Missing chat URL.")?;
        let model = env::var("FERRON_CHAT_MODEL").map_err(|_| "Missing chat model.")?;
        let url = Url::parse(&endpoint).map_err(|_| "Invalid FERRON_CHAT_URL.")?;
        if url.scheme() != "https"
            && !(url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")))
        {
            return Err("Use HTTPS for remote chat endpoints.".into());
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(Policy::none())
            .build()
            .map_err(|_| "Could not initialize chat.")?;
        let mut request = client.post(url).json(&self.payload(&model, question));
        if let Some(path) = env::var_os("FERRON_CHAT_KEY_FILE") {
            let file = fs::File::open(PathBuf::from(path))
                .map_err(|_| "Cannot open FERRON_CHAT_KEY_FILE.")?;
            let meta = file.metadata().map_err(|_| "Cannot check key file.")?;
            if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() > 4096 {
                return Err("Use a private API key file with permissions 600.".into());
            }
            let key = std::io::read_to_string(file).map_err(|_| "Cannot read API key.")?;
            request = request.bearer_auth(key.trim());
        }
        let response = request
            .send()
            .map_err(|_| "Couldn't reach the chat provider. Local controls still work.")?;
        if !response.status().is_success() {
            return Err(format!("Chat provider returned {}.", response.status()));
        }
        let body: Value = response.json().map_err(|_| "Invalid chat response.")?;
        let answer = body["choices"][0]["message"]["content"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("The provider returned no text.")?;
        self.history.push((question.into(), answer.into()));
        if self.history.len() > 4 {
            self.history.remove(0);
        }
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_text_messages() {
        let chat = Conversation {
            history: vec![("Hi".into(), "Hello".into())],
        };
        let payload = chat.payload("test", "Why?");
        assert_eq!(payload["messages"].as_array().unwrap().len(), 4);
        assert_eq!(payload["messages"][3]["content"], "Why?");
        assert!(payload.get("tools").is_none());
    }
}
