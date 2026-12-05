# Contributing to Hızır

Thanks for helping! Bug reports, ideas and pull requests are all welcome.

## Before you start

- For bigger changes, open an issue first so we can agree on the approach.
- Package manager is **Bun** (`bun install`, `bun run …`); please do not commit npm/yarn lockfiles.

## Ground rules

- Code comments and error messages in **English**. User-facing text goes through i18n
  (`app/src/lib/i18n/{en,tr}.ts`, Rust side `app/src-tauri/src/i18n.rs`): add every new string
  in both languages.
- Colours only through the variables in `app/src/lib/tokens/tokens.css`; both light and dark
  themes must work.
- Architecture is hexagonal: `hizir-core` does no I/O, adapters live in `hizir-infra`, wiring in
  `app/src-tauri/src/composition.rs`. UI follows Atomic Design
  (`atoms → molecules → organisms → templates → pages`).
- No `unsafe` (the only exception is `app/src-tauri/src/power.rs`, with a `SAFETY` comment).
- When Rust types shared with the UI change, regenerate them: `cargo test -p hizir-core --features ts`.

## Checks

Run these before opening a pull request; CI runs the same:

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd app && bun run check && bun run lint && bun run test
```

## Pull requests

Keep them focused, describe what changed and how you tested it, and add tests for engine
changes (`tests/` has a local HTTP server with Range support and fault injection).
