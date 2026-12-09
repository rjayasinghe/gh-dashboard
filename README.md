# gh-dashboard

A terminal dashboard that aggregates your GitHub pull requests and issues across multiple GitHub
hosts (github.com and GitHub Enterprise Server instances) into one place. Written in Rust with
[ratatui](https://ratatui.rs); runs on macOS and Linux (Windows is best-effort).

- Three panes: sections, items grouped by host, and an item detail view with markdown body and comments.
- Uses the [`gh` CLI](https://cli.github.com) for all GitHub access, so authentication, the OS keychain
  and Enterprise hosts work exactly as they do for `gh`.
- Search across everything, vim-style keys, 5-minute auto-refresh, desktop notifications.
- Themeable: eight built-in themes, per-colour overrides and custom theme files.

## Install

### Homebrew (macOS and Linux)

```sh
brew install rjayasinghe/tap/gh-dashboard
```

This builds from source and installs the `gh` CLI as a dependency. Authenticate `gh` as described
below before the first run.

### From source

See [Build and run](#build-and-run).

## Prerequisites

- [Rust](https://rustup.rs) 1.88+ (to build from source; not needed with Homebrew)
- [`gh` CLI](https://cli.github.com) on `PATH`, authenticated for each host you want to use

## Authentication

```sh
gh auth login                                   # github.com
gh auth login --hostname github.mycompany.com   # GitHub Enterprise Server
gh auth status --hostname github.mycompany.com  # verify
```

The queries need the `repo` and `read:org` scopes (granted automatically by browser OAuth).
No tokens are stored by gh-dashboard.

## Build and run

```sh
cargo run --release
# or install it into ~/.cargo/bin
cargo install --path .
gh-dashboard --help
```

| Option | Meaning |
|---|---|
| `-c, --config <PATH>` | Config file (default: see below, or `$GH_DASHBOARD_CONFIG`) |
| `-t, --theme <NAME>` | Theme, overriding `[tui] theme` |
| `--list-themes` | List built-in themes and the customisable colour roles |

## Configuration

Create the config file (a [`config.toml.sample`](config.toml.sample) is included):

| Platform | Default location |
|---|---|
| macOS, Linux | `$XDG_CONFIG_HOME/gh-dashboard/config.toml`, falling back to `~/.config/gh-dashboard/config.toml` |
| Windows | `%APPDATA%\gh-dashboard\config.toml` |

```toml
[github]
hosts = [
  "github.com",
  "github.mycompany.com",
]
```

Only the hosts listed here are contacted. Unknown tables in the file are ignored.

### “My issues” tab (optional)

A second issues tab that runs a **single-repository** search: open issues assigned to you, minus
excluded labels. The tab is hidden and the query is not run unless **`host`** and **`repository`**
are set under `[my_issues]` (the legacy name `[my_dod_issues]` is also accepted). `host` is a
hostname only (no `https://`) and must be listed in `[github] hosts`.

| Key | Meaning |
|---|---|
| `host` | **Required.** Hostname, e.g. `github.example.org`. |
| `repository` or `repo` | **Required.** `owner/name`. |
| `exclude_labels` (or legacy `exclude_label`) | Comma-separated labels; issues with any of them are omitted. |

```toml
[my_issues]
host = "github.example.org"
repository = "acme/mobile-app"
exclude_labels = "waiting on reporter, blocked external"
```

### “Issue queue” tab (optional)

Open issues with **no assignee** in one repository that carry **at least one** of the listed labels.
**`host`**, **`repository`** (or `repo`) and **`include_labels`** (comma-separated, matched with `OR`)
are all required; otherwise the tab stays hidden.

```toml
[issue_queue]
host = "github.example.org"
repository = "acme/support-tickets"
include_labels = "ready for triage, needs review"
```

### Notifications

```toml
[notifications]
enabled = true        # master switch
new_items = true      # an item appeared
updates = true        # an item was updated
comments = true       # a new comment (one banner per comment)
state_changes = true  # open → merged/closed, draft ↔ ready
```

All categories are on by default. At most 10 banners are sent per refresh, plus a summary. Nothing
is sent when there is no cached snapshot to compare against (first run). Banners use `osascript` on
macOS, `notify-send` on Linux/BSD (install `libnotify`) and a PowerShell toast on Windows; if the tool
is missing, notifications are silently skipped. Changed items are also marked with `●` in the list
until you select them.

### Themes

Built-in: `default` (ANSI colours — follows your terminal palette), `dark`, `light`, `solarized`,
`gruvbox`, `nord`, `catppuccin`, `mono`.

```toml
[tui]
theme = "nord"
# theme_file = "~/.config/gh-dashboard/themes/example.toml"

# Override individual roles on top of the theme (and theme_file):
[tui.colors]
accent = "#ff9e64"
review_changes = "red"
```

Colour values are `#rrggbb`, ANSI names (`red`, `lightblue`, `darkgray`, …), 0–255 palette indices, or
`default`. Roles: `fg`, `bg`, `muted`, `subtle`, `accent`, `border`, `border_focused`, `selection_bg`,
`success`, `warning`, `error`, `draft`, `state_open`, `state_closed`, `state_merged`, `review_approved`,
`review_changes`, `review_pending`, `comment_author`, `label_fg`, `label_bg`, `link`, `code`,
`heading`, `flag`. See [`themes/example.toml`](themes/example.toml) for a theme file.

Resolution order: `--theme` > `[tui] theme` > `default`; then `theme_file`, then `[tui.colors]`
(a `--theme` flag skips `theme_file`). `T` switches to a plain built-in theme without overrides.
`NO_COLOR` forces the `mono` theme, and RGB colours are mapped to the 256-colour palette when the
terminal does not advertise truecolor (`COLORTERM=truecolor`, Windows Terminal, iTerm2, WezTerm, …).

## Keys

| Key | Action |
|---|---|
| `j` / `k`, `↓` / `↑` | Move selection (scrolls the detail pane / changes section when that pane has focus) |
| `g` / `G` | First / last |
| `h` / `l`, `←` / `→` | Move focus between sidebar, list and detail |
| `Tab` / `Shift-Tab`, `1`–`5` | Next / previous section, jump to section |
| `PgUp` / `PgDn`, `Ctrl-u` / `Ctrl-d` | Scroll the detail pane |
| `o` / `Enter` | Open the selected item in the browser |
| `/` or `Ctrl-f` | Search all items (title, repo, author, number, labels); `Enter` jumps to the result |
| `r` / `F5` | Refresh now (also every 5 minutes) |
| `T` | Cycle through the built-in themes |
| `?` | Help |
| `q` / `Ctrl-c` | Quit |

Terminals narrower than 90 columns show the sidebar plus either the list or the detail pane
(switch with `h` / `l`).

## Local cache

Fetched items are cached so the list is populated instantly on start (`snapshot.json`, JSON):

| Platform | Location |
|---|---|
| macOS | `~/Library/Application Support/GhDashboard/` |
| Linux | `~/.local/share/gh-dashboard/` |
| Windows | `%LOCALAPPDATA%\gh-dashboard\` |

Override the file with `GH_DASHBOARD_SNAPSHOT`. Sync is one-way (GitHub → cache). If a host fails to
refresh (network error, expired token, …) its previously cached items are kept. The macOS location
and format are the same as the earlier SwiftUI app's, so an existing cache keeps working.

## Platform notes

- **Terminal font:** the UI uses a few Unicode symbols (`✔ ✖ ◔ ● ▸ ⠋`); use a font that has them
  (any modern terminal font does). On Windows use Windows Terminal rather than legacy `conhost`.
- **Browser:** `o` opens the item with the OS default handler (`open`, `xdg-open`, `start`).
- **Linux notifications** need `notify-send` (package `libnotify-bin` / `libnotify`).

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
```

CI runs these on Linux. macOS is verified locally; Windows is best-effort and untested (the
platform-specific parts — paths and notification commands — are unit-tested on every OS).

A tracked pre-commit hook runs the same three commands before each commit that touches Rust code.
Enable it once per clone:

```sh
git config core.hooksPath .githooks
```

| Module | Role |
|---|---|
| `config.rs` | `config.toml` parsing (`[github]`, `[my_issues]`, `[issue_queue]`, `[notifications]`, `[tui]`) |
| `github.rs` | `gh api graphql` client: query, paging and retry rules |
| `snapshot.rs` | `snapshot.json` cache, merge-by-host |
| `change.rs`, `notify.rs` | change detection and desktop banners |
| `app.rs` | application state and key handling |
| `theme.rs`, `markdown.rs` | themes; markdown to styled text |
| `ui/` | rendering |

## Contributing

`main` is protected. Open changes from a feature branch and merge via pull request after CI passes.
