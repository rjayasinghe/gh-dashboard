# AGENTS.md

Instructions for coding agents (and humans) working in this repository. Architecture and module
overview: see [`CLAUDE.md`](CLAUDE.md) and [`README.md`](README.md).

## Before every commit — mandatory

Run the full check suite and make sure it passes. Do not commit (or push) with failures.

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

If `cargo fmt --check` fails, run `cargo fmt` and re-run the checks. Fix clippy warnings instead of
silencing them.

This is enforced by a tracked git hook (`.githooks/pre-commit`) that runs the three commands whenever
a commit touches `src/`, `themes/`, `Cargo.toml` or `Cargo.lock`. Enable it once per clone:

```bash
git config core.hooksPath .githooks
```

Never bypass the hook with `--no-verify` to get a failing change committed. CI repeats the same
checks on Linux for every pull request.

## Other rules

- Update `changelog.md` under `## [Unreleased]` for user-visible changes (see `CLAUDE.md`).
- Keep the code portable: no hard-coded path separators, `$HOME` assumptions, or OS-specific tools
  outside the platform helpers in `config.rs`, `snapshot.rs` and `notify.rs`.
- Tests must not depend on the environment (`NO_COLOR`, `COLORTERM`, `XDG_CONFIG_HOME`, a real `gh`
  login, network access, …).
- Platform support: macOS and Linux are supported. macOS is verified locally by the maintainer, CI
  runs on Linux only. Windows is best-effort and untested.
