use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{DashboardItem, Section, ts};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;
const FILE_NAME: &str = "snapshot.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema_version: u32,
    pub items: Vec<DashboardItem>,
    #[serde(with = "ts")]
    pub saved_at: DateTime<Utc>,
}

impl Snapshot {
    pub fn new(items: Vec<DashboardItem>) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            items,
            saved_at: Utc::now(),
        }
    }
}

/// macOS: `~/Library/Application Support/GhDashboard/snapshot.json` (the location the earlier
/// macOS app used, so an existing cache keeps working). Elsewhere: the platform's local data dir
/// (`~/.local/share/gh-dashboard`, `%LOCALAPPDATA%\gh-dashboard`). Overridable with
/// `GH_DASHBOARD_SNAPSHOT`.
pub fn default_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("GH_DASHBOARD_SNAPSHOT")
        && !p.is_empty()
    {
        return Some(PathBuf::from(p));
    }
    let dirs = directories::BaseDirs::new()?;
    let dir = if cfg!(target_os = "macos") {
        dirs.data_dir().join("GhDashboard")
    } else {
        dirs.data_local_dir().join("gh-dashboard")
    };
    Some(dir.join(FILE_NAME))
}

/// Returns `None` when there is no usable cache (missing, unreadable, or a newer schema).
pub fn load(path: &Path) -> Option<Snapshot> {
    let data = fs::read(path).ok()?;
    let snap: Snapshot = serde_json::from_slice(&data).ok()?;
    if snap.schema_version > CURRENT_SCHEMA_VERSION {
        return None;
    }
    Some(snap)
}

pub fn save(path: &Path, snapshot: &Snapshot) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let json = serde_json::to_vec(snapshot).map_err(std::io::Error::other)?;
    let tmp = dir.join(format!(".{FILE_NAME}.tmp"));
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

/// Items for hosts that refreshed successfully are replaced; items for failed hosts are kept from
/// `previous`. Optional sections that are no longer configured are dropped. Result is sorted by
/// host, then most recently updated first, then number.
pub fn merge_by_host(
    previous: &[DashboardItem],
    fetched: Vec<DashboardItem>,
    successful_hosts: &HashSet<String>,
    my_issues_enabled: bool,
    issue_queue_enabled: bool,
) -> Vec<DashboardItem> {
    let mut merged = fetched;
    merged.extend(
        previous
            .iter()
            .filter(|i| !successful_hosts.contains(&i.host))
            .cloned(),
    );
    merged.retain(|i| match i.section {
        Section::MyDoDIssues => my_issues_enabled,
        Section::IssueQueue => issue_queue_enabled,
        _ => true,
    });
    merged.sort_by(|a, b| {
        a.host
            .cmp(&b.host)
            .then(b.updated_at.cmp(&a.updated_at))
            .then(a.number.cmp(&b.number))
    });
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ReviewStatus, testing::item};
    use chrono::Duration;

    #[test]
    fn round_trips_through_disk() {
        let dir = std::env::temp_dir().join(format!("ghd-snap-{}", std::process::id()));
        let path = dir.join("snapshot.json");
        let mut i = item("a", Section::MyPrs);
        i.review_status = Some(ReviewStatus::ChangesRequested);
        save(&path, &Snapshot::new(vec![i.clone()])).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.items, vec![i]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_swift_written_snapshot() {
        let json = r#"{"schemaVersion":2,"savedAt":"2026-12-03T09:11:00Z","items":[{
            "id":"github.com-pr-a/b-1","number":1,"title":"T","body":"B","url":"https://x/1",
            "host":"github.com","repo":"a/b","state":"OPEN","isDraft":true,
            "createdAt":"2026-12-01T10:00:00Z","updatedAt":"2026-12-02T10:00:00Z",
            "author":"me","labels":["bug"],"section":"myPRs",
            "comments":[{"id":"c1","author":"x","body":"hi","createdAt":"2026-12-02T11:00:00Z"}]
        }]}"#;
        let snap: Snapshot = serde_json::from_str(json).unwrap();
        assert_eq!(snap.items[0].section, Section::MyPrs);
        assert!(snap.items[0].is_draft);
        assert_eq!(snap.items[0].review_status, None);
        let out = serde_json::to_string(&snap).unwrap();
        assert!(out.contains("\"savedAt\":\"2026-12-03T09:11:00Z\""));
        assert!(!out.contains("reviewStatus"));
    }

    #[test]
    fn newer_schema_is_ignored() {
        let dir = std::env::temp_dir().join(format!("ghd-snap-new-{}", std::process::id()));
        let path = dir.join("snapshot.json");
        let mut s = Snapshot::new(vec![]);
        s.schema_version = CURRENT_SCHEMA_VERSION + 1;
        save(&path, &s).unwrap();
        assert!(load(&path).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_hosts_keep_cached_items() {
        let mut old_a = item("old-a", Section::MyPrs);
        old_a.host = "a.example".into();
        let mut old_b = item("old-b", Section::MyPrs);
        old_b.host = "b.example".into();
        let mut new_a = item("new-a", Section::MyPrs);
        new_a.host = "a.example".into();

        let ok: HashSet<String> = ["a.example".to_string()].into();
        let merged = merge_by_host(&[old_a, old_b], vec![new_a], &ok, true, true);
        let ids: Vec<_> = merged.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["new-a", "old-b"]);
    }

    #[test]
    fn disabled_sections_are_dropped_and_sort_is_stable() {
        let mut a = item("a", Section::MyDoDIssues);
        let mut b = item("b", Section::MyPrs);
        let mut c = item("c", Section::MyPrs);
        a.host = "h".into();
        b.host = "h".into();
        c.host = "h".into();
        c.updated_at += Duration::hours(1);
        let ok: HashSet<String> = ["h".to_string()].into();
        let merged = merge_by_host(&[], vec![a, b, c], &ok, false, false);
        let ids: Vec<_> = merged.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b"]);
    }
}
