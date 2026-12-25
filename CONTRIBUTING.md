# Contributing

Thanks for considering a contribution to Ferron. This repository contains
several cooperating Rust crates, so please keep changes focused and preserve
the boundaries between the shell, settings application, shared services, UI,
and theme assets.

## Before you start

- Check existing issues and discussions for related work.
- For a substantial feature or behavior change, discuss the approach before
  investing in a large implementation.
- Keep each pull request focused; separate unrelated fixes or refactors.
- Do not include generated build output, local configuration, credentials, or
  unrelated formatting changes.

## Development setup

Use a Rust toolchain that supports edition 2024. The repository root is a
Cargo workspace for `ferron-shell`, `ferron-services`, `ferron-ui`,
`ferron-themes`, and `bustd`. The settings application at
`crates/ferron-settings` and the compositor at `crates/compositor` are separate
Cargo projects and are not included in the root workspace.

For workspace changes, run the checks relevant to the crates you touched:

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
```

The commands above skip the settings application. When working on it, run:

```sh
cargo fmt --manifest-path crates/ferron-settings/Cargo.toml -- --check
cargo check --manifest-path crates/ferron-settings/Cargo.toml
cargo test --manifest-path crates/ferron-settings/Cargo.toml
```

When working on the compositor, follow its own
[`README.md`](crates/compositor/README.md) and
[`CONTRIBUTING.md`](crates/compositor/CONTRIBUTING.md).

## Code and documentation

- Follow the surrounding code's patterns, naming, formatting, and error
  handling.
- Prefer small, direct changes over unrelated cleanup.
- Add focused tests for behavior introduced or corrected by the change.
- Update user or developer documentation when behavior, setup, or commands
  change.
- Do not commit machine-specific settings, build output, or secrets.

## Pull requests

Please include:

1. A concise summary of the problem and the change.
2. The relevant tests, checks, or manual verification performed.
3. Any platform, service, hardware, or configuration assumptions.
4. Screenshots or a short recording for visible UI changes, when useful.

Keep commits understandable and make sure the branch builds before requesting
review. Respond to review feedback with focused follow-up commits and explain
any comments you choose not to address.

## Reporting issues

Include the steps to reproduce, expected and actual behavior, relevant error
output, and environment details such as distribution, compositor/session, and
hardware when applicable. Remove passwords, tokens, and other private
information from logs before sharing them.
