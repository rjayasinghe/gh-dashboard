# Changelog

All notable changes for this project are described in this file. Release tags refer to the app and automation as shipped in the repository at that commit.

## [Unreleased]

## [2.0.0] — 2026-12-09

### Added

- **Homebrew tap**: install with `brew install rjayasinghe/tap/gh-dashboard` (builds from source and installs the `gh` CLI dependency). Tagged releases publish a GitHub release and update the tap formula automatically.
- **Rust terminal UI** replaces the SwiftUI app, built with [ratatui](https://ratatui.rs). Same three-pane layout (sections sidebar, items grouped by host, detail pane with markdown body and comments), search overlay (`/`), vim-style keys, and a 5-minute auto-refresh. Runs on macOS and Linux (Windows is best-effort).
- **`gh` CLI for GitHub access** (`gh api graphql`): authentication, the OS keychain and GitHub Enterprise hosts are handled by `gh`; no tokens are read or stored by the dashboard.
- **Themes**: eight built-in themes (`default`, `dark`, `light`, `solarized`, `gruvbox`, `nord`, `catppuccin`, `mono`), selectable with `[tui] theme = "…"` or `--theme`, cyclable at runtime with `T`, with per-role overrides in `[tui.colors]` and custom theme files via `[tui] theme_file`. Honours `NO_COLOR` and falls back to 256 colours without truecolor support.
- **Cross-platform desktop notifications** for new items, updates, new comments and state changes, following the existing `[notifications]` settings: `osascript` on macOS, `notify-send` on Linux, a PowerShell toast on Windows. No banners are sent when there is no cached snapshot to compare with.
- **Per-platform default paths**: config in `$XDG_CONFIG_HOME` / `~/.config/gh-dashboard` (`%APPDATA%\gh-dashboard` on Windows); cache in the platform data dir. The existing `config.toml` and the macOS `snapshot.json` keep working unchanged.
- CI runs format, clippy and tests on Linux.

### Changed

- **GitHub Actions**: pinned `actions/checkout` in CI to the full commit hash of v7.0.1.

### Removed

- The SwiftUI macOS app, its Swift package, `.app` bundling and signing scripts, and the release workflow that built them.

### Fixed

- **macOS app icon**: removed the opaque white outer background and added transparent padding so the icon no longer shows white borders in the Dock. *(Applied to the removed macOS app.)*

## [1.3.0] — 2026-10-28

### Fixed

- **Text size (⌘+/⌘−) rendering broken on macOS 27**: replaced `scaleEffect` (which clips and distorts layout at non-default scales) with a custom `fontScale` environment key and `scaledFont()` modifier — only text point sizes change, layout geometry stays fixed.
- **App crash on launch on macOS 27**: `UNUserNotificationCenter.current()` now called on the main actor, fixing an assertion failure introduced in macOS 27.
- **Build failure with Command Line Tools on macOS 27**: `@State` on class-type properties requires `SwiftUIMacros`, which CLT no longer ships; replaced with a `StateObject`-backed wrapper and moved transient search state into `DashboardViewModel`.

## [1.1.0] — 2026-05-28

### Added

- **Adjustable text size**: increase or decrease the UI font scale with **⌘+** / **⌘−** (reset with **⌘0**); the chosen scale persists across launches.
- **⌘F search overlay**: Spotlight-style floating panel searches all loaded items across every section by title, repo, author, issue/PR number, and labels. Clicking a result switches to that item's section and opens it in the detail pane; keyboard navigation (↑↓ / Return) and Escape to dismiss are supported.
- **Optional filtered tabs**: **My issues** and **Issue queue** sidebar sections, configurable via `[my_do_d_issues]` / `[issue_queue]` blocks in `config.toml`; sections are hidden when their settings are absent.
- **Developer ID signing and notarization**: release workflow can produce Developer ID–signed and notarized artifacts when the required secrets are configured.
- **DMG release artifact**: tagged releases now publish a **DMG** alongside the ZIP on the [Releases](https://github.com/rjayasinghe/gh-dashboard/releases) page (originally shipped in **v1.0.1**).

### Changed

- **Repo layout flattened**: contents of `macOS/` moved to the repo root; the Swift Package now lives at the top level.
- **Config parsing consolidated** into `TomlConfigParsing`, with section-detection fixes for multi-line host blocks.
- **Review/state model**: replaced ad-hoc string statuses with enums; snapshot schema migrated to **v2** with backward-compatible loading.
- **GraphQL client hardened**: transport abstraction, retries, and stable comment IDs; injectable services and `os.Logger` throughout for testability and diagnostics.
- **Background refresh paused** while the app is inactive (driven by `scenePhase`) to avoid unnecessary network activity.
- **Credential loading is async**, removing keychain access from the main thread on startup.
- **`FlowLayout` extracted** into a reusable component.
- **Tests migrated** from the `CoreTests` executable harness to a proper **XCTest** target invoked via `swift test`.
- **CI/release workflow**: fixed permissions for asset uploads and pinned to a future-proof GitHub Actions Node runtime; CI now mirrors the test runner.
- **README**: prioritizes the Gatekeeper "open anyway" workaround for users without a Developer ID build.

### Fixed

- **Font scaling on macOS** now uses `scaleEffect` instead of `dynamicTypeSize`, which had no effect on macOS.
- **GraphQL decoding** tolerates optional response data fields that previously caused decoding failures.
- **`DashboardItem.body`** handling and CI alignment so `CoreTests` runs cleanly under `swift test`.

### Removed

- **`@_exported` Foundation re-export** from Core; downstream files import Foundation explicitly.

## [1.0.1] — 2026-05-07

### Added

- **DMG artifact** attached to GitHub Releases alongside the ZIP, providing a friendlier download for non-CLI users.

### Fixed

- **Release workflow permissions** so tagged builds can upload assets (the gap that prevented binaries from being attached to **v1.0.0**).

## [1.0.0] — 2026-05-06

First tagged version of **gh-dashboard** as a native macOS app (commit `586f221`).

### Scope

- **Platform**: macOS 14+ app built with **SwiftUI** and Swift 6 (Swift Package at the repo root; originally lived under `macOS/` and was flattened post-1.0.0).
- **Multi-host GitHub**: Query **github.com** and **GitHub Enterprise Server** hosts listed in `~/.config/gh-dashboard/config.toml`; only configured hosts are contacted.
- **Authentication**: Reuses **GitHub CLI** (`gh`) OAuth tokens from `~/.config/gh/hosts.yml` — no separate token storage in the app config.
- **Data source**: **GraphQL** search for open **pull requests** and **issues**; shows repo, author, labels, draft state, URLs, and derived **review status** for PRs.
- **UI**: Sidebar sections, list and **detail** views; **Markdown** rendering for PR/issue bodies and comments.
- **Offline / resilience**: **Local JSON cache** under `~/Library/Application Support/GhDashboard/snapshot.json`; cache loads on launch; failed host refreshes keep that host’s previous items while successful hosts update (merge-by-host behavior).
- **Distribution**: **`build-app.sh`** assembles **GhDashboard.app** (ad-hoc signed) with app icon resources.
- **Quality**: **`CoreTests`** executable harness (GraphQL decoding, review status, comments ordering, TOML config, snapshot round-trip, `SnapshotStore` I/O, merge-by-host coverage).
- **Automation (at this tag)**: **Release** workflow on `v*` tags (ZIP of the app bundle) and **CI** workflow for pull requests to `main` (build + test runner).

### GitHub Releases note for v1.0.0

The **v1.0.0** tag was created before workflow token permissions allowed uploading assets, so **no GitHub Release binaries** were published for this tag. Use **v1.0.1** or later for downloadable **ZIP** and **DMG** artifacts on the [Releases](https://github.com/rjayasinghe/gh-dashboard/releases) page.
