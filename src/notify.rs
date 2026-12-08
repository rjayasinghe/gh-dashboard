use std::future::Future;

use tokio::process::Command;

use crate::change::DashboardChange;
use crate::model::IssueState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub subtitle: String,
    pub body: String,
}

pub trait Notifier: Send + Sync {
    fn notify(&self, n: &Notification) -> impl Future<Output = ()> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    /// Linux and the BSDs.
    Unix,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Unix
        }
    }
}

/// A process to run for one banner. Notification text is only ever passed as separate arguments
/// or environment variables (never spliced into a shell command), except for AppleScript where it
/// is escaped into string literals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: &'static str,
    pub args: Vec<String>,
    pub envs: Vec<(&'static str, String)>,
}

const WINDOWS_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]
$e = { param($s) [System.Security.SecurityElement]::Escape($s) }
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$(& $e $env:GHD_TITLE)</text><text>$(& $e $env:GHD_SUBTITLE)</text><text>$(& $e $env:GHD_BODY)</text></binding></visual></toast>")
$toast = New-Object Windows.UI.Notifications.ToastNotification $xml
$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)"#;

pub fn command_for(platform: Platform, n: &Notification) -> CommandSpec {
    match platform {
        Platform::MacOs => CommandSpec {
            program: "osascript",
            args: vec!["-e".to_string(), applescript(n)],
            envs: vec![],
        },
        Platform::Unix => {
            let body = if n.subtitle.is_empty() {
                n.body.clone()
            } else {
                format!("{}\n{}", n.subtitle, n.body)
            };
            CommandSpec {
                program: "notify-send",
                // `--` stops option parsing so item text starting with `-` stays text.
                args: vec![
                    "--app-name=gh-dashboard".to_string(),
                    "--".to_string(),
                    n.title.clone(),
                    body,
                ],
                envs: vec![],
            }
        }
        Platform::Windows => CommandSpec {
            program: "powershell.exe",
            args: vec![
                "-NoProfile".to_string(),
                "-NonInteractive".to_string(),
                "-WindowStyle".to_string(),
                "Hidden".to_string(),
                "-Command".to_string(),
                WINDOWS_SCRIPT.to_string(),
            ],
            envs: vec![
                ("GHD_TITLE", n.title.clone()),
                ("GHD_SUBTITLE", n.subtitle.clone()),
                ("GHD_BODY", n.body.clone()),
            ],
        },
    }
}

/// Desktop banners through the platform's own tooling: `osascript` (macOS), `notify-send`
/// (Linux/BSD) or a PowerShell toast (Windows). Silently does nothing when the tool is missing or
/// fails, so notifications never get in the way of the UI.
#[derive(Debug, Clone, Copy)]
pub struct DesktopNotifier {
    platform: Platform,
}

impl Default for DesktopNotifier {
    fn default() -> Self {
        Self {
            platform: Platform::current(),
        }
    }
}

impl Notifier for DesktopNotifier {
    async fn notify(&self, n: &Notification) {
        let spec = command_for(self.platform, n);
        let mut cmd = Command::new(spec.program);
        cmd.args(&spec.args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        for (k, v) in &spec.envs {
            cmd.env(k, v);
        }
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), cmd.status()).await;
    }
}

/// Maximum banners per refresh; the remainder is summarised in one extra banner.
pub const MAX_BANNERS: usize = 10;

pub async fn deliver<N: Notifier>(notifier: &N, changes: &[DashboardChange]) {
    let notes = describe_all(changes);
    for n in &notes {
        notifier.notify(n).await;
    }
}

pub fn describe_all(changes: &[DashboardChange]) -> Vec<Notification> {
    let mut out: Vec<Notification> = changes.iter().take(MAX_BANNERS).map(describe).collect();
    if changes.len() > MAX_BANNERS {
        out.push(Notification {
            title: "gh-dashboard".to_string(),
            subtitle: String::new(),
            body: format!("…and {} more changes", changes.len() - MAX_BANNERS),
        });
    }
    out
}

pub fn describe(change: &DashboardChange) -> Notification {
    let item = change.item();
    let kind = if item.section.is_pr_section() {
        "PR"
    } else {
        "Issue"
    };
    let title = format!("{} #{}", item.repo, item.number);
    let (subtitle, body) = match change {
        DashboardChange::NewItem(i) => (format!("New {kind}"), i.title.clone()),
        DashboardChange::Updated { new, .. } => (format!("{kind} updated"), new.title.clone()),
        DashboardChange::NewComment { item, comment } => (
            format!("New comment by {}", comment.author),
            first_chars(&comment.body, 140, &item.title),
        ),
        DashboardChange::StateChanged { old, new } => {
            let what = if new.state != old.state {
                match new.state {
                    IssueState::Merged => format!("{kind} merged"),
                    IssueState::Closed => format!("{kind} closed"),
                    IssueState::Open => format!("{kind} reopened"),
                }
            } else if new.is_draft {
                format!("{kind} marked as draft")
            } else {
                format!("{kind} ready for review")
            };
            (what, new.title.clone())
        }
    };
    Notification {
        title,
        subtitle,
        body,
    }
}

fn first_chars(s: &str, max: usize, fallback: &str) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return fallback.to_string();
    }
    if flat.chars().count() <= max {
        flat
    } else {
        let cut: String = flat.chars().take(max).collect();
        format!("{cut}…")
    }
}

/// Escapes text for use inside an AppleScript double-quoted string literal. Control characters
/// are flattened to spaces so item text can never break out of the literal.
pub fn escape_applescript(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub fn applescript(n: &Notification) -> String {
    let mut script = format!(
        "display notification \"{}\" with title \"{}\"",
        escape_applescript(&n.body),
        escape_applescript(&n.title)
    );
    if !n.subtitle.is_empty() {
        script.push_str(&format!(
            " subtitle \"{}\"",
            escape_applescript(&n.subtitle)
        ));
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemComment, Section, testing::item};
    use chrono::Utc;

    #[test]
    fn escapes_quotes_backslashes_and_newlines() {
        assert_eq!(escape_applescript(r#"a"b\c"#), r#"a\"b\\c"#);
        assert_eq!(escape_applescript("a\nb\tc"), "a b c");
    }

    #[test]
    fn injection_attempt_stays_inside_literal() {
        let n = Notification {
            title: "t".into(),
            subtitle: String::new(),
            body: r#"x" & (do shell script "rm -rf ~") & ""#.into(),
        };
        let s = applescript(&n);
        assert_eq!(
            s,
            r#"display notification "x\" & (do shell script \"rm -rf ~\") & \"" with title "t""#
        );
    }

    fn note() -> Notification {
        Notification {
            title: "-rf acme/app #1".into(),
            subtitle: "PR merged".into(),
            body: "Fix \"things\" & <stuff>".into(),
        }
    }

    #[test]
    fn macos_uses_osascript_with_escaped_script() {
        let c = command_for(Platform::MacOs, &note());
        assert_eq!(c.program, "osascript");
        assert_eq!(c.args[0], "-e");
        assert!(
            c.args[1].contains(r#"Fix \"things\" & <stuff>"#),
            "{:?}",
            c.args
        );
    }

    #[test]
    fn unix_uses_notify_send_with_option_terminator() {
        let c = command_for(Platform::Unix, &note());
        assert_eq!(c.program, "notify-send");
        let dashdash = c.args.iter().position(|a| a == "--").unwrap();
        assert_eq!(c.args[dashdash + 1], "-rf acme/app #1");
        assert_eq!(c.args[dashdash + 2], "PR merged\nFix \"things\" & <stuff>");
        assert!(c.envs.is_empty());
    }

    #[test]
    fn windows_passes_text_through_environment_not_the_script() {
        let c = command_for(Platform::Windows, &note());
        assert_eq!(c.program, "powershell.exe");
        assert!(c.args.iter().all(|a| !a.contains("things")));
        assert!(
            c.envs
                .contains(&("GHD_BODY", "Fix \"things\" & <stuff>".to_string()))
        );
        assert!(
            c.envs
                .contains(&("GHD_TITLE", "-rf acme/app #1".to_string()))
        );
    }

    #[test]
    fn describes_each_change_kind() {
        let pr = item("a", Section::MyPrs);
        let issue = item("b", Section::MyIssues);

        let n = describe(&DashboardChange::NewItem(issue.clone()));
        assert_eq!(n.title, "acme/app #1");
        assert_eq!(n.subtitle, "New Issue");

        let mut merged = pr.clone();
        merged.state = IssueState::Merged;
        let n = describe(&DashboardChange::StateChanged {
            old: pr.clone(),
            new: merged,
        });
        assert_eq!(n.subtitle, "PR merged");

        let n = describe(&DashboardChange::NewComment {
            item: pr,
            comment: ItemComment {
                id: "c".into(),
                author: "bob".into(),
                body: "looks\n\ngood".into(),
                created_at: Utc::now(),
            },
        });
        assert_eq!(n.subtitle, "New comment by bob");
        assert_eq!(n.body, "looks good");
    }

    #[test]
    fn caps_banner_count_with_summary() {
        let changes: Vec<_> = (0..13)
            .map(|i| DashboardChange::NewItem(item(&format!("i{i}"), Section::MyPrs)))
            .collect();
        let notes = describe_all(&changes);
        assert_eq!(notes.len(), MAX_BANNERS + 1);
        assert_eq!(notes.last().unwrap().body, "…and 3 more changes");
    }
}
