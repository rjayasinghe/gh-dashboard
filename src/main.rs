mod app;
mod change;
mod config;
mod github;
mod markdown;
mod model;
mod notify;
mod snapshot;
mod theme;
mod ui;

use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::Utc;
use crossterm::event::{Event, EventStream, KeyEventKind};
use futures::StreamExt;
use ratatui::DefaultTerminal;
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval};

use app::{Action, App, HostResult};
use theme::Theme;

const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_millis(250);

const HELP: &str = "\
gh-dashboard — terminal dashboard for your GitHub pull requests and issues

USAGE:
    gh-dashboard [OPTIONS]

OPTIONS:
    -c, --config <PATH>   Config file (default: ~/.config/gh-dashboard/config.toml,
                          %APPDATA%\\gh-dashboard\\config.toml on Windows, or
                          $GH_DASHBOARD_CONFIG)
    -t, --theme <NAME>    Theme to use (overrides [tui] theme)
        --list-themes     List built-in themes and customisable colour roles
    -h, --help            Show this help
    -V, --version         Show version

Authentication is delegated to the GitHub CLI: run `gh auth login --hostname <host>`
for every host listed in the config.
";

#[derive(Debug, Default)]
struct Cli {
    config: Option<String>,
    theme: Option<String>,
    list_themes: bool,
    help: bool,
    version: bool,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-c" | "--config" => {
                cli.config = Some(it.next().context("--config needs a path")?);
            }
            "-t" | "--theme" => {
                cli.theme = Some(it.next().context("--theme needs a name")?);
            }
            "--list-themes" => cli.list_themes = true,
            "-h" | "--help" => cli.help = true,
            "-V" | "--version" => cli.version = true,
            other => {
                if let Some(v) = other.strip_prefix("--config=") {
                    cli.config = Some(v.to_string());
                } else if let Some(v) = other.strip_prefix("--theme=") {
                    cli.theme = Some(v.to_string());
                } else {
                    bail!("unknown argument: {other}\n\n{HELP}");
                }
            }
        }
    }
    Ok(cli)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = parse_args(std::env::args().skip(1))?;
    if cli.help {
        print!("{HELP}");
        return Ok(());
    }
    if cli.version {
        println!("gh-dashboard {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if cli.list_themes {
        println!("Built-in themes: {}", theme::BUILTIN_NAMES.join(", "));
        println!("Colour roles:    {}", Theme::ROLE_NAMES.join(", "));
        return Ok(());
    }

    let config_path = cli
        .config
        .or_else(|| {
            std::env::var("GH_DASHBOARD_CONFIG")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| config::default_path().to_string_lossy().into_owned());
    let config = config::load(&config_path).map_err(|e| e.to_string());
    let tui_settings = config.as_ref().map(|c| c.tui.clone()).unwrap_or_default();
    let (theme, warnings) = Theme::resolve(&tui_settings, cli.theme.as_deref());

    let mut app = App::new(config, theme, warnings);
    let snapshot_path = snapshot::default_path();
    if let Some(snap) = snapshot_path.as_deref().and_then(snapshot::load) {
        app.load_cache(snap);
    }

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app, snapshot_path.as_deref()).await;
    ratatui::restore();
    result
}

fn start_refresh(app: &mut App, tx: &mpsc::UnboundedSender<Vec<HostResult>>) {
    if app.is_loading {
        return;
    }
    let Some(cfg) = app.config.clone() else {
        return;
    };
    app.is_loading = true;
    let tx = tx.clone();
    tokio::spawn(async move {
        let runner = github::GhCli;
        let fetches = cfg.hosts.iter().map(|host| {
            let my = cfg.my_issues.as_ref();
            let queue = cfg.issue_queue.as_ref();
            let runner = &runner;
            async move {
                let result = github::fetch_all(runner, host, my, queue)
                    .await
                    .map_err(|e| e.to_string());
                (host.clone(), result)
            }
        });
        let results = futures::future::join_all(fetches).await;
        let _ = tx.send(results);
    });
}

async fn run(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    snapshot_path: Option<&std::path::Path>,
) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<HostResult>>();
    let mut events = EventStream::new();

    let mut tick = interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // The first tick fires immediately, which doubles as the initial refresh.
    let mut refresh = interval(REFRESH_INTERVAL);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        terminal.draw(|f| ui::draw(f, app))?;

        tokio::select! {
            ev = events.next() => {
                match ev {
                    Some(Ok(Event::Key(key))) if key.kind != KeyEventKind::Release => {
                        match app.handle_key(key) {
                            Action::None => {}
                            Action::Quit => app.quit = true,
                            Action::Refresh => start_refresh(app, &tx),
                            Action::OpenUrl(url) => {
                                let _ = open::that_detached(url);
                            }
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(e.into()),
                    None => break,
                }
            }
            Some(results) = rx.recv() => {
                let outcome = app.apply_refresh(results, Utc::now());
                if let (Some(path), Some(snap)) = (snapshot_path, outcome.snapshot.as_ref()) {
                    let _ = snapshot::save(path, snap);
                }
                if !outcome.notify.is_empty() {
                    let changes = outcome.notify;
                    tokio::spawn(async move {
                        notify::deliver(&notify::DesktopNotifier::default(), &changes).await;
                    });
                }
            }
            _ = tick.tick() => {
                app.tick = app.tick.wrapping_add(1);
            }
            _ = refresh.tick() => start_refresh(app, &tx),
        }

        if app.quit {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_flags() {
        let cli = parse_args(args(&["-c", "x.toml", "--theme=nord", "--list-themes"])).unwrap();
        assert_eq!(cli.config.as_deref(), Some("x.toml"));
        assert_eq!(cli.theme.as_deref(), Some("nord"));
        assert!(cli.list_themes);
    }

    #[test]
    fn rejects_unknown_and_incomplete_flags() {
        assert!(parse_args(args(&["--nope"])).is_err());
        assert!(parse_args(args(&["--config"])).is_err());
    }
}
