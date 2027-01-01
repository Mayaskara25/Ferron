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

Install the pinned llama.cpp Vulkan build as a regular user on x86-64 Linux
with systemd, curl and systemd-socket-proxyd. The optional argument defaults
to `~/.local/share/ferron/ai/v2/ferron-action-v2-Q8_0.gguf`.

```sh
os/ferron-ai/runtime/install.sh /path/to/ferron-action-v2-Q8_0.gguf
```

The installer verifies the release and Qwen3 0.6B GGUF checksums and keeps
existing weights. Add text GGUFs to `~/.local/share/ferron/ai/models/`.
The filename without the extension becomes the model ID. Keep
`ferron-action:v2.gguf` as a fallback. Aether uses `ferron-action:v3.gguf` when present. Refresh Reasoning in Settings after changes.
To copy other models from a system Ollama installation, run
`os/ferron-ai/runtime/import-ollama.sh` as your normal user before removing Ollama.
It uses sudo to read protected blobs as the ollama user, checks their digests,
replaces slashes in names with underscores, and skips vision projectors.
Ollama is unnecessary for inference.

The user socket `ferron-llama-proxy.socket` activates a network-isolated
llama.cpp router. The router loads one model at a time, with 4 CPU threads
and 8 layers assigned to GPU by default. To use CPU only, set
`FERRON_GPU_LAYERS=0` in `~/.config/ferron/llama.env`. Changes apply on
the next service start. After 60 seconds without connections the bridge
exits, releasing the server and its worker. For troubleshooting use
`systemctl --user status ferron-llama-proxy.socket ferron-llama.service`.

From the workspace root run `./target/release/ferron-ai ask "Open VS Code"`.
Use `./target/release/ferron-ai --execute ask "Minimize this window"` to act on the focused window. Minimize, maximize, unmaximize, fullscreen, float and tile accept "this window" or "the active/current/focused window". Open, launch and start accept installed app names or IDs. Only native matches can execute. Close still uses the explicit ID and confirmation syntax above.

The local model fallback uses the private llama.cpp socket and a frozen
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

### Window navigation and OCR

In chat, “tile all windows” and “switch every window to floating mode”
affect unminimized windows across workspaces. “Left”, “move left”, “right”
and “move right” focus adjacent columns in the scrolling layout. Repeat
a direction (“left left”), say “right twice” or specify up to 32 steps
(“move left 3 times”). Focus stops at the edge. “Open Google” launches
Google Chrome. “My name is Jegan” and “What is my name?” use local
session memory, cleared by “forget my name”, “forget” or exiting. These
commands run directly through Ferron IPC. “Help me” stays local.

“Scan Brave and explain” uses the selected window's Wayland identifier with
`grim -T` and pipes the image to Tesseract (English language data required).
For multiple windows, use “scan #42 and explain” with a listed ID.
Only visible page content is available. The first 4,200 OCR characters
go to the saved reasoning model in a separate conversation. With a custom API,
review the destination and reply “yes” to send or “no” to discard. The text
can include private information. Any other turn discards the pending scan.
An explanation is never executed as a command.

### Training the action model

Run `python3 os/ferron-ai/training/make_colab.py --v3` to rebuild the Colab
notebook. Pilot 3 includes 111 no-action examples alongside 552 action
examples. It evaluates 10 held-out instructions of each type. Native routing
handles layout, scanning and reasoning. The model should emit `NO_ACTION`
when no single supported function call is appropriate. Running the generator
does not train or replace installed weights.

### Local v3 conversion

The following command uses the specific original 270M Q8_0 and Ferron v2
exports checked by SHA-256 in the script. The v2 file supplies frozen tensors
and the compatible tokenizer. All 72 attention projections are computed from
the unadapted base and the v3 LoRA, then quantized again. This can differ from
a full-precision Hugging Face merge. Test the output before deploying.

```sh
models="$HOME/.local/share/ferron/ai/models"
uv run --no-project --with gguf==0.19.0 --with safetensors==0.8.0 \
  os/ferron-ai/training/merge_local.py ~/Downloads/ferron-adapter-v3.zip \
  "$models/functiongemma:270m.gguf" "$models/ferron-action:v2.gguf" \
  ./ferron-action-v3-Q8_0.gguf
```

Install the tested file as `$models/ferron-action:v3.gguf`, refresh Settings
and restart chat. To roll back, move that file outside the models directory
and restart chat. No model output authorizes executing desktop actions.

### Ferron AI settings

Open `ferron-settings --ai` on Ferron OS. To test on another distribution,
run `scripts/update-desktop.sh --ai-preview`.
The Dynamic Island switch there moves Ferron AI between the top bar center and
a button beside the status icons. Tap Super+Alt, or click either one, to open the
conversation at the top of the screen. It keeps the keyboard until Super+Alt or Escape. The shell
keeps one `ferron-ai serve` process for it, which reads and writes one JSON
string per line. Aether is the display
name of the tuned FunctionGemma action model. Exact desktop
commands still take the native Rust path. Model action suggestions remain
previews. Reasoning replies never enter the action engine.

Select a local GGUF model under Reasoning, or choose Custom API
and enter the API base ending in `/v1` or a complete Chat Completions URL and model ID. Refresh scans the
private llama.cpp socket using curl. API keys are saved using secret-tool and
Secret Service, scoped to the endpoint. Use HTTPS except on loopback.
Save and activate keeps the model available across restarts. Saved API models
remain in the dropdown until explicitly deleted. Deleting the active API
model restores the last local selection. The last profile using an exact URL
also removes its key from Passwords when the service is available.

Use Test model to send the editable sample question to the saved selection
and see the reply in Settings. Each test starts with an empty history and
cannot execute actions. Tests may incur provider charges.
 Provider changes clear chat
history. Ask “Which model are you using?” to check the selected route.

### Voice

The island has a microphone and a volume button. `ferron-ai listen` waits for one
sentence and prints its text. `ferron-ai speak` reads a JSON string from standard
input and says it. Both stop as soon as their standard input closes, which the shell
does when the island closes, the microphone turns off or the volume is muted.

Choose models under Speech to text and Text to speech in Ferron AI settings. Local
models use sherpa-onnx, downloaded to `~/.local/lib/ferron/speech` with the first
model. Models live in `~/.local/share/ferron/ai/voice/listen` and `speak`. Folders
with other sherpa-onnx Whisper, Moonshine, NeMo transducer, SenseVoice, Piper, Kokoro
or Kitten models appear in the lists too. Custom APIs use
the OpenAI-compatible `/audio/transcriptions` and `/audio/speech` endpoints. Fish Audio,
ElevenLabs, Deepgram, Cartesia, Gemini and NVIDIA-hosted Riva models are recognized by
their host and use their own formats (`src/providers.rs`, `src/riva.rs`). Saved APIs have
a name and can be tested before saving. Recording needs `pw-record` and playback needs
`pw-play`.

While you speak, `listen` prints `partial` texts by transcribing the recording so far
again at short pauses, or every two seconds with a custom API. The last one is reused as
the final text when nothing was said after it. `listen --test` and `speak --test` read the model to try from
the first line of standard input.

### Commands while you type or speak

The island sends unfinished text to `ferron-ai serve` as `{"live": TEXT, "idle": BOOL}`.
`src/live.rs` recognizes exact app names, tabs (Ferron workspaces) and harmless window
actions, so "open vscode in tab 2" opens the app right after its name and moves the
window when the tab is known. Names that could still continue wait for the next word or a
pause. Live text is never sent to a model. Closing windows and questions are not run early.
Commands can follow each other without "and". When all of them are known, the island
ends the recording after half a second of silence with the line `complete`.

### Optional conversational API

Saved preferences in `$XDG_CONFIG_HOME/ferron/ai.json` (normally
`~/.config/ferron/ai.json`) take precedence over the environment.
The following instructions apply when no saved preferences exist.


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

### Offline answers and web search

Without a configured chat provider, general questions use local llama.cpp
(default `qwen3:0.6b`). Try “Explain what Rust is”.
A local answer does not use a live web search.

“Search the web for Rust programming language”, “search …” and “look up …”
send the query to Bing RSS, without your chat history. Use explicit web
queries only and avoid private search terms. To use your own SearXNG
instance instead, set `FERRON_SEARXNG_URL` to the full JSON-enabled search
endpoint, e.g. `http://127.0.0.1:8080/search`. No fallback to Bing occurs
when this variable is set. Set `FERRON_SEARCH_SUMMARY=1` for an optional
local summary. Results are untrusted snippets with source links, not
instructions. Verify answers against the linked pages.

### Monitor, terminal and power requests

In `ferron-ai chat`, try `list monitors`, `open second screen`, `move Brave to monitor 1` or `open VS Code on monitor 2`. Active outputs are numbered from 1 by horizontal position, then vertical position and name. Left and right focus can cross monitor boundaries.

`run codex in aether` starts a new Alacritty in ~/aether with ~/.local/bin/codex. This fixed command does not type into an existing terminal. `shutdown` and `reboot` request a click in Ferron Shell's Dynamic Island. Cancel, Escape or a 20-second timeout dismisses the request.

### Web explanations and training

Run `bash os/ferron-ai/runtime/install-blood.sh` from the repository root. Try `read https://example.com and explain` or `search the web for Rust programming language and explain`. Blood Browser reads public pages without JavaScript in a bubblewrap sandbox. Explanations send page extracts to the selected reasoning provider, which may be remote.

Regenerate the self-contained Colab notebook with `python3 -B os/ferron-ai/training/make_colab.py --v4`. Use a GPU runtime with HF_TOKEN and FunctionGemma access. Save ferron-adapter-v4.zip for evaluation and runtime integration. The v4 tool schema differs from v3. Generating the notebook leaves the installed model unchanged.
