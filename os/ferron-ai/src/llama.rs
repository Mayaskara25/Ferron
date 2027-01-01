//! Local inference is isolated from API credentials and the desktop action dispatcher.
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::Value;
use std::{env, path::PathBuf, time::Duration};

pub fn post(path: &str, body: Value) -> Result<Value, String> {
    let socket =
        PathBuf::from(env::var_os("XDG_RUNTIME_DIR").ok_or("Missing user runtime directory.")?)
            .join("ferron-llama/server.sock");
    let client = Client::builder()
        .no_proxy()
        .unix_socket(socket)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|_| "Cannot initialize llama.cpp client.")?;
    let response = client
        .post(format!("http://localhost/{path}"))
        .json(&body)
        .send()
        .map_err(|_| "Cannot reach llama.cpp. Check systemctl --user status ferron-llama.")?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "llama.cpp returned {status} for {}. Check the GGUF files and refresh Ferron AI.",
            body["model"]
        ));
    }
    response
        .json()
        .map_err(|_| "Invalid llama.cpp response.".into())
}
