use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use thiserror::Error;
use toml::{Table, Value};

const APP_DIR: &str = "gh-dashboard";

/// `$XDG_CONFIG_HOME` or `~/.config` on macOS and Linux (where `gh` keeps its config too);
/// `%APPDATA%` on Windows.
pub fn default_path() -> PathBuf {
    let base = if cfg!(windows) {
        directories::BaseDirs::new().map(|d| d.config_dir().to_path_buf())
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| directories::BaseDirs::new().map(|d| d.home_dir().join(".config")))
    };
    base.unwrap_or_else(|| PathBuf::from("."))
        .join(APP_DIR)
        .join("config.toml")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyIssuesSettings {
    pub host: String,
    pub repository: String,
    pub exclude_labels: Vec<String>,
}

impl MyIssuesSettings {
    pub fn search_query(&self) -> String {
        let mut parts = vec![
            format!("repo:{}", self.repository),
            "is:issue".to_string(),
            "is:open".to_string(),
            "assignee:@me".to_string(),
            "archived:false".to_string(),
        ];
        for label in &self.exclude_labels {
            let inner = label.trim().replace('"', "");
            if !inner.is_empty() {
                parts.push(format!("-label:\"{inner}\""));
            }
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueQueueSettings {
    pub host: String,
    pub repository: String,
    pub include_labels: Vec<String>,
}

impl IssueQueueSettings {
    /// Empty when there are no include labels.
    pub fn search_query(&self) -> String {
        let clauses: Vec<String> = self
            .include_labels
            .iter()
            .map(|l| l.trim().replace('"', ""))
            .filter(|l| !l.is_empty())
            .map(|l| format!("label:\"{l}\""))
            .collect();
        if clauses.is_empty() {
            return String::new();
        }
        let mut parts = vec![
            format!("repo:{}", self.repository),
            "is:issue".to_string(),
            "is:open".to_string(),
            "no:assignee".to_string(),
            "archived:false".to_string(),
        ];
        if clauses.len() == 1 {
            parts.push(clauses[0].clone());
        } else {
            parts.push(format!("({})", clauses.join(" OR ")));
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationSettings {
    pub enabled: bool,
    pub new_items: bool,
    pub updates: bool,
    pub comments: bool,
    pub state_changes: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            new_items: true,
            updates: true,
            comments: true,
            state_changes: true,
        }
    }
}

/// `[tui]` table. Ignored by the Swift app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TuiSettings {
    pub theme: Option<String>,
    pub theme_file: Option<String>,
    pub colors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub hosts: Vec<String>,
    pub my_issues: Option<MyIssuesSettings>,
    pub issue_queue: Option<IssueQueueSettings>,
    pub notifications: NotificationSettings,
    pub tui: TuiSettings,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error(
        "Config file not found at {0}\n\nCreate it with:\n\n[github]\nhosts = [\n  \"github.com\",\n]"
    )]
    NotFound(String),
    #[error("Config at {0} has no hosts listed under [github]")]
    NoHosts(String),
    #[error("Could not read config at {path}: {message}")]
    Read { path: String, message: String },
    #[error("Invalid TOML in {path}: {message}")]
    Parse { path: String, message: String },
}

/// Expands a leading `~` (`~`, `~/…` or `~\…`) to the home directory.
pub fn expand_tilde(path: &str) -> PathBuf {
    let home = || directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    if path == "~"
        && let Some(home) = home()
    {
        return home;
    }
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
        && let Some(home) = home()
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

pub fn load(path: &str) -> Result<AppConfig, ConfigError> {
    let expanded = expand_tilde(path);
    load_from(&expanded)
}

pub fn load_from(path: &Path) -> Result<AppConfig, ConfigError> {
    let display = path.display().to_string();
    if !path.exists() {
        return Err(ConfigError::NotFound(display));
    }
    let contents = std::fs::read_to_string(path).map_err(|e| ConfigError::Read {
        path: display.clone(),
        message: e.to_string(),
    })?;
    parse(&contents, &display)
}

pub fn parse(contents: &str, display_path: &str) -> Result<AppConfig, ConfigError> {
    let table: Table = contents
        .parse()
        .map_err(|e: toml::de::Error| ConfigError::Parse {
            path: display_path.to_string(),
            message: e.to_string(),
        })?;

    let hosts = table
        .get("github")
        .and_then(Value::as_table)
        .and_then(|g| g.get("hosts"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if hosts.is_empty() {
        return Err(ConfigError::NoHosts(display_path.to_string()));
    }

    Ok(AppConfig {
        hosts,
        my_issues: parse_my_issues(&table),
        issue_queue: parse_issue_queue(&table),
        notifications: parse_notifications(&table),
        tui: parse_tui(&table),
    })
}

fn string_of(t: &Table, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| t.get(*k))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Labels may be a comma-separated string (as documented) or a TOML array.
fn labels_of(t: &Table, keys: &[&str]) -> Vec<String> {
    let Some(v) = keys.iter().find_map(|k| t.get(*k)) else {
        return vec![];
    };
    match v {
        Value::String(s) => split_labels(s),
        Value::Array(a) => a
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => vec![],
    }
}

pub fn split_labels(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_my_issues(table: &Table) -> Option<MyIssuesSettings> {
    let section = ["my_issues", "my_dod_issues"]
        .iter()
        .find_map(|n| table.get(*n).and_then(Value::as_table))?;
    let host = string_of(section, &["host"]);
    let repository = string_of(section, &["repository", "repo"]);
    if host.is_empty() || repository.is_empty() {
        return None;
    }
    Some(MyIssuesSettings {
        host,
        repository,
        exclude_labels: labels_of(
            section,
            &[
                "exclude_labels",
                "excludeLabels",
                "exclude_label",
                "excludeLabel",
            ],
        ),
    })
}

fn parse_issue_queue(table: &Table) -> Option<IssueQueueSettings> {
    let section = table.get("issue_queue").and_then(Value::as_table)?;
    let host = string_of(section, &["host"]);
    let repository = string_of(section, &["repository", "repo"]);
    let include_labels = labels_of(
        section,
        &[
            "include_labels",
            "includeLabels",
            "include_label",
            "includeLabel",
        ],
    );
    if host.is_empty() || repository.is_empty() || include_labels.is_empty() {
        return None;
    }
    Some(IssueQueueSettings {
        host,
        repository,
        include_labels,
    })
}

fn bool_of(t: &Table, keys: &[&str], default: bool) -> bool {
    match keys.iter().find_map(|k| t.get(*k)) {
        Some(Value::Boolean(b)) => *b,
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => default,
        },
        Some(Value::Integer(i)) => match i {
            1 => true,
            0 => false,
            _ => default,
        },
        _ => default,
    }
}

fn parse_notifications(table: &Table) -> NotificationSettings {
    let d = NotificationSettings::default();
    let Some(t) = table.get("notifications").and_then(Value::as_table) else {
        return d;
    };
    NotificationSettings {
        enabled: bool_of(t, &["enabled"], d.enabled),
        new_items: bool_of(t, &["new_items", "newItems"], d.new_items),
        updates: bool_of(t, &["updates"], d.updates),
        comments: bool_of(t, &["comments"], d.comments),
        state_changes: bool_of(t, &["state_changes", "stateChanges"], d.state_changes),
    }
}

fn parse_tui(table: &Table) -> TuiSettings {
    let Some(t) = table.get("tui").and_then(Value::as_table) else {
        return TuiSettings::default();
    };
    let non_empty = |k: &str| {
        t.get(k)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let colors = t
        .get("colors")
        .and_then(Value::as_table)
        .map(|c| {
            c.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.trim().to_string())))
                .collect()
        })
        .unwrap_or_default();
    TuiSettings {
        theme: non_empty("theme"),
        theme_file: non_empty("theme_file"),
        colors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_path_ends_with_app_config() {
        let p = default_path();
        assert!(
            p.ends_with(Path::new("gh-dashboard").join("config.toml")),
            "{p:?}"
        );
    }

    #[test]
    fn tilde_expansion() {
        let home = directories::BaseDirs::new()
            .unwrap()
            .home_dir()
            .to_path_buf();
        assert_eq!(expand_tilde("~"), home);
        assert_eq!(expand_tilde("~/a/b"), home.join("a/b"));
        assert_eq!(expand_tilde("~\\a"), home.join("a"));
        assert_eq!(expand_tilde("/abs/~/x"), PathBuf::from("/abs/~/x"));
        assert_eq!(expand_tilde("~user/x"), PathBuf::from("~user/x"));
    }

    fn p(s: &str) -> Result<AppConfig, ConfigError> {
        parse(s, "test.toml")
    }

    #[test]
    fn multi_line_hosts() {
        let cfg =
            p("[github]\nhosts = [\n  \"github.com\",\n  # \"x\",\n  \"ghe.example.org\",\n]\n")
                .unwrap();
        assert_eq!(cfg.hosts, vec!["github.com", "ghe.example.org"]);
        assert!(cfg.my_issues.is_none());
        assert!(cfg.issue_queue.is_none());
        assert_eq!(cfg.notifications, NotificationSettings::default());
    }

    #[test]
    fn missing_or_empty_hosts_is_an_error() {
        assert!(matches!(
            p("[github]\nhosts = []\n"),
            Err(ConfigError::NoHosts(_))
        ));
        assert!(matches!(p("x = 1\n"), Err(ConfigError::NoHosts(_))));
        assert!(matches!(p("[github"), Err(ConfigError::Parse { .. })));
    }

    #[test]
    fn my_issues_with_legacy_names_and_aliases() {
        let cfg = p("[github]\nhosts=[\"h\"]\n[my_dod_issues]\nhost=\"h\"\nrepo=\"acme/app\"\nexclude_label=\" a b , c ,,\"\n").unwrap();
        let m = cfg.my_issues.unwrap();
        assert_eq!(m.repository, "acme/app");
        assert_eq!(m.exclude_labels, vec!["a b", "c"]);
        assert_eq!(
            m.search_query(),
            "repo:acme/app is:issue is:open assignee:@me archived:false -label:\"a b\" -label:\"c\""
        );
    }

    #[test]
    fn my_issues_requires_host_and_repository() {
        assert!(
            p("[github]\nhosts=[\"h\"]\n[my_issues]\nhost=\"h\"\n")
                .unwrap()
                .my_issues
                .is_none()
        );
        assert!(
            p("[github]\nhosts=[\"h\"]\n[my_issues]\nrepository=\"a/b\"\n")
                .unwrap()
                .my_issues
                .is_none()
        );
    }

    #[test]
    fn issue_queue_query_shapes() {
        let one = IssueQueueSettings {
            host: "h".into(),
            repository: "a/b".into(),
            include_labels: vec!["x".into()],
        };
        assert_eq!(
            one.search_query(),
            "repo:a/b is:issue is:open no:assignee archived:false label:\"x\""
        );
        let two = IssueQueueSettings {
            include_labels: vec!["x".into(), "y z".into()],
            ..one.clone()
        };
        assert!(
            two.search_query()
                .ends_with("(label:\"x\" OR label:\"y z\")")
        );
        let none = IssueQueueSettings {
            include_labels: vec![],
            ..one
        };
        assert_eq!(none.search_query(), "");
    }

    #[test]
    fn issue_queue_requires_include_labels() {
        let missing = "[github]\nhosts=[\"h\"]\n[issue_queue]\nhost=\"h\"\nrepository=\"a/b\"\n";
        assert!(p(missing).unwrap().issue_queue.is_none());
        let ok = "[github]\nhosts=[\"h\"]\n[issue_queue]\nhost=\"h\"\nrepository=\"a/b\"\ninclude_labels=\"x, y\"\n";
        assert_eq!(
            p(ok).unwrap().issue_queue.unwrap().include_labels,
            vec!["x", "y"]
        );
    }

    #[test]
    fn notifications_partial_override() {
        let cfg =
            p("[github]\nhosts=[\"h\"]\n[notifications]\ncomments = false\nupdates = \"off\"\n")
                .unwrap();
        assert!(cfg.notifications.enabled);
        assert!(!cfg.notifications.comments);
        assert!(!cfg.notifications.updates);
        assert!(cfg.notifications.new_items);
    }

    #[test]
    fn unknown_sections_are_ignored_and_tui_is_parsed() {
        let cfg = p(r##"
[github]
hosts = ["github.com"]

[workspaces]
roots = ["~/src"]

[[workspace_repositories]]
host = "github.com"
repository = "a/b"

[agent]
provider = "opencode"

[tui]
theme = "nord"
theme_file = "~/t.toml"

[tui.colors]
accent = "#88c0d0"
error = "red"
"##)
        .unwrap();
        assert_eq!(cfg.tui.theme.as_deref(), Some("nord"));
        assert_eq!(cfg.tui.theme_file.as_deref(), Some("~/t.toml"));
        assert_eq!(
            cfg.tui.colors.get("accent").map(String::as_str),
            Some("#88c0d0")
        );
        assert_eq!(cfg.tui.colors.len(), 2);
    }
}
