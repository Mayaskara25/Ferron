# Ferron action engine

Build from the workspace root with `cargo build --release -p ferron-ai`.
The CLI runs once, prints JSON and exits. It needs the current Ferron session
(`NIRI_SOCKET`) for window commands, `ferron-apps` for applications,
`wpctl` for audio, and `brightnessctl` for backlight control.

```sh
ai=./target/release/ferron-ai
"$ai" apps
"$ai" windows
"$ai" open vscode                       # preview
"$ai" --execute open vscode
"$ai" --execute focus 42                # also restores minimized windows
"$ai" --execute minimize 42
"$ai" --execute fullscreen 42 on
"$ai" --execute maximize 42 off
"$ai" --execute floating 42 off
"$ai" --execute split 42 43
"$ai" --execute --confirm-close 42 close 42
"$ai" --execute volume 40               # 0–100 percent
"$ai" --execute brightness 60           # 1–100 percent
"$ai" json '{"action":"split","left":42,"right":43}'
```

Use current IDs from `windows`. Open accepts an exact desktop ID, a unique
desktop ID stem or a unique display name. Preview validates the request
without dispatching it. A dispatched request acknowledges submission.
Applications can still prompt for unsaved work or take time to start.

Split uses two distinct, unminimized windows on one workspace. Stacked
columns are rejected. It exits fullscreen and maximization, tiles both
windows, requests equal widths and checks adjacency and focus. Client
minimum widths can affect sizing. The sequence is not atomic. Recheck
the layout after an error before retrying.

## Integrating a model

Deserialize only the proposed action into `ferron_ai::Action`. Keep
`Mode` under trusted caller control. Preview first, apply the session and
user permission policy, and dispatch only the approved action. A close
requires separate confirmation bound to the same window ID. Never let
model output supply CLI flags or shell commands. The engine has no
model, persistent listener or microphone access.

## Local language preview

Import the exported model once with Ollama. In the extracted bundle directory:

```sh
printf 'FROM ./ferron-action-v2-Q8_0.gguf\nPARAMETER num_ctx 2048\n' > Modelfile
ollama create ferron-action:v2 -f Modelfile
```

From the workspace root run `./target/release/ferron-ai ask "Open VS Code"`.
Use `./target/release/ferron-ai --execute ask "Minimize this window"` to act on the focused window. Minimize, maximize, unmaximize, fullscreen, float and tile accept "this window" or "the active/current/focused window". Open, launch and start accept installed app names or IDs. Only native matches can execute. Close still uses the explicit ID and confirmation syntax above.

The model fallback requires curl and local Ollama on port 11434. It uses a frozen
FunctionGemma v2 prompt and sends a shortlist of apps or up to twelve
window records with titles replaced by app IDs. Larger desktops are ranked by focus, named matches and workspace. Generated proposals are always preview-only.
The guard covers common negative phrases only. Do not pipe proposals into
execution. The same model can guess wrong even for valid action IDs.

## Interactive terminal

Run `./target/release/ferron-ai chat`. Exact native commands execute immediately.
Other model suggestions are previews only. Replies come from Rust, using live
Ferron state where available. Greetings and capability questions work offline.

Try "Open Firefox", "Minimize it", "Restore it", "Make it fullscreen" and
"What apps are open?". "It" refers to the last tracked window in this session.
"This window" uses current keyboard focus. Type "forget" to clear the reference
or "exit" to leave. Chat history is not saved. Fullscreen and maximize replies
acknowledge the request because window snapshots omit those flags.

### Optional conversational API

Setting both variables below automatically routes recognized general questions to the OpenAI-compatible
Chat Completions endpoint. No prefix is required. Unset FERRON_CHAT_URL to disable it.
The provider receives the question and up to four previous
API exchanges from this session. The router uses English phrases and can misclassify input. Keep private details out of questions. No window list or tool definitions are attached. Answers are printed as text and never executed.
Type `forget` to clear local session context. Provider retention is separate.

In Bash, replace the endpoint and model with your provider's values:

```bash
export FERRON_CHAT_URL='https://provider.example/v1/chat/completions'
export FERRON_CHAT_MODEL='your-model-id'
export FERRON_CHAT_KEY_FILE="$HOME/.config/ferron/chat.key"
mkdir -p "$HOME/.config/ferron"
(umask 077; set -C; read -rsp 'API key: ' key && printf '%s' "$key" > "$FERRON_CHAT_KEY_FILE")
echo
ferron-ai chat
```

Use a private key file (mode 600). Omit FERRON_CHAT_KEY_FILE for an
unauthenticated local server. HTTP is allowed only on loopback. The key
file contains plaintext. Only use a trusted URL belonging to that key's provider.
