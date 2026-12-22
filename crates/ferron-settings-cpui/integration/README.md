# Ferron desktop integration

Run these commands from the Aether repository root. The settings app and oo7 use independent Cargo workspaces.

## Desktop alerts

```sh
rtk cargo build --release --manifest-path crates/ferron-settings-cpui/Cargo.toml
install -Dm755 crates/ferron-settings-cpui/target/release/ferron-settings-cpui ~/.local/bin/ferron-settings-cpui
install -Dm644 crates/ferron-settings-cpui/integration/ferron-alerts.service ~/.config/systemd/user/ferron-alerts.service
systemctl --user daemon-reload
systemctl --user enable --now ferron-alerts.service
```

Existing Aether configurations need the ferron-auth window rule from the end of crates/compositor/resources/default-config.kdl. Preview it with `ferron-settings-cpui --fingerprint`.

The watcher listens to fprintd verification signals on the system bus. These can also come from graphical applications. It cannot identify password-only terminal prompts. Dismiss closes the reminder. Use Password shows how to continue in the originating program and closes after three seconds. Only that program can cancel its authentication or advance its PAM conversation.

Aether starts the installed PolicyKit agent for commands that request authorization through PolicyKit. The agent owns its own credential dialog. Fingerprint events do not contain the requesting command or a password response channel.

The watcher requires read access to the bustd journal and a desktop notification daemon. A confirmed exit produces one notification with the process name. Previewing the fingerprint window never starts a verification.

## oo7 Secret Service

The session script selects oo7 for this user and disables legacy wallet activation. It requires the graphical secret prompter supplied by plasma-workspace. Its desktop environment override applies only to the daemon. Close client applications and keep an encrypted backup of your original wallet before switching.

```sh
CARGO_TARGET_DIR="$PWD/target/oo7" rtk cargo build --manifest-path crates/oo7/Cargo.toml --release --locked -p oo7-daemon --bin oo7-daemon
install -Dm755 target/oo7/release/oo7-daemon ~/.local/bin/oo7-daemon
sh crates/ferron-settings-cpui/integration/oo7-session.sh
```

Sign out and back in to release the old provider. Check the service with `ferron-settings-cpui --credentials`. Compatible encrypted wallets migrate on unlock through the system prompt. Keep the original encrypted files while verifying clients. Applications using a native wallet API or a private browser profile may require separate configuration.
