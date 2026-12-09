# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
cargo test                                    # all tests (unit + ratatui TestBackend render tests)
cargo test config::                           # a module / single test by name filter
cargo clippy --all-targets -- -D warnings     # CI enforces warnings as errors
cargo fmt                                     # CI runs `cargo fmt --check`
cargo run --release                           # run the TUI (needs a TTY and an authenticated `gh`)

# cross-platform sanity checks from any host (no linker needed)
rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-msvc
cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

Set `GH_DASHBOARD_SNAPSHOT=/some/tmp/file.json` when running manually to avoid touching the real cache
(and to avoid notification banners on the first refresh).

**Before every commit run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and
`cargo test --locked`** — see `AGENTS.md`. A tracked pre-commit hook does this
(`git config core.hooksPath .githooks`).

## Architecture

A single binary crate (`gh-dashboard`, edition 2024, MSRV 1.88). Data flow:

```
config.toml → config.rs ─┐
                          ├→ github.rs (spawns `gh api graphql`) → [DashboardItem] → snapshot.rs (cache)
gh CLI (auth, keychain) ──┘                                              ↓
                                                                      app.rs (state + keys)
                                                       change.rs → notify.rs        ↓
                                                                               ui/ (ratatui)
```

- **`config.rs`** — real TOML parsing (`toml` crate). Accepts legacy/alias keys (`[my_dod_issues]`, `repo`,
  `exclude_label`, …). Unknown tables are ignored, so one config file can carry other tools' settings.
  `[tui]` holds theme settings.
- **`github.rs`** — GraphQL search via `gh api graphql --hostname <host> --input -` (request body on stdin).
  The `GraphQlRunner` trait lets tests script responses; `fetch_all` runs the section queries
  concurrently, `fetch_section` pages through results. Retries 429/502/503 and transient network errors.
- **`snapshot.rs`** — `snapshot.json` (schema v2, ISO8601 dates without fractional seconds, camelCase keys).
  `merge_by_host` keeps cached items for hosts whose refresh failed. The macOS path and format are
  compatible with the earlier SwiftUI app; don't change field names without bumping the schema version.
- **`change.rs` / `notify.rs`** — pure diff between refreshes, then per-platform banners
  (`osascript` / `notify-send` / PowerShell toast). `command_for(Platform, …)` is pure so all three
  backends are unit-tested on every OS. Notification text must never be spliced into a shell command.
- **`app.rs`** — all state and key handling, independent of rendering; returns `Action`s
  (`Quit`, `Refresh`, `OpenUrl`) for the event loop in `main.rs`. No notifications when there was no
  baseline snapshot.
- **`theme.rs`** — semantic colour roles (`theme_roles!` macro generates the struct, `set()` and the
  role list). The UI must only use theme roles, never hard-coded colours. `finalize()` applies
  `NO_COLOR` and the truecolor→256-colour downgrade.
- **`markdown.rs`** — pulldown-cmark → styled `Line`s. **`ui/`** — rendering (`mod.rs` layout + sidebar +
  footer, `list.rs`, `detail.rs`, `overlays.rs`, `util.rs`).

## Cross-platform rules

- Never assume `/` separators, `$HOME`, or a macOS-only tool outside `notify.rs`/`snapshot.rs`/`config.rs`
  path helpers. Use `directories` and `PathBuf`.
- Filter only `KeyEventKind::Release` (Windows reports press *and* release).
- Support: macOS (verified locally) and Linux (CI). Windows is best-effort and untested.
- Tests must not depend on the environment (`NO_COLOR`, `COLORTERM`, `XDG_CONFIG_HOME`, …).

## Changelog

Maintain `changelog.md` alongside any notable change — new features, bug fixes, user-visible behavior changes,
config or schema changes. Add an entry under `## [Unreleased]` (grouped as **Added / Changed / Fixed / Removed**)
in the same change as the code. Skip purely internal refactors, test-only changes, and doc tweaks with no user impact.
