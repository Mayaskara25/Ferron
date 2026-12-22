# Contributing to the Ferron compositor

Follow the repository's [contribution guide](../../CONTRIBUTING.md) for
general development and pull-request guidance.

The compositor is a separate Cargo workspace. Run its formatting, build, and
tests from this directory so Cargo uses the correct workspace:

```sh
cargo fmt --all -- --check
cargo check
cargo test
```

Keep changes focused, preserve upstream license and attribution notices, and
include relevant test results in your pull request.
