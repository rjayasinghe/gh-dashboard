use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// ISO8601 timestamps without fractional seconds, matching the Swift `.iso8601` coding strategy
/// so both apps can read and write the same `snapshot.json`.
pub mod ts {
    use chrono::{DateTime, SecondsFormat, Utc};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(dt: &DateTime<Utc>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&dt.to_rfc3339_opts(SecondsFormat::Secs, true))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DateTime<Utc>, D::Error> {
        let raw = String::deserialize(d)?;
        DateTime::parse_from_rfc3339(&raw)
            .map(|dt| dt.with_timezone(&Utc))
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Section {
    #[serde(rename = "myPRs")]
    MyPrs,
    #[serde(rename = "reviewNeeded")]
    ReviewNeeded,
    #[serde(rename = "myIssues")]
    MyIssues,
    #[serde(rename = "myDoDIssues")]
    MyDoDIssues,
    #[serde(rename = "issueQueue")]
    IssueQueue,
}

impl Section {
    pub const ALL: [Section; 5] = [
        Section::MyPrs,
        Section::ReviewNeeded,
        Section::MyIssues,
        Section::MyDoDIssues,
        Section::IssueQueue,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::MyPrs => "My PRs",
            Section::ReviewNeeded => "Review Needed",
            Section::MyIssues => "Issues",
            Section::MyDoDIssues => "My issues",
            Section::IssueQueue => "Issue queue",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Section::MyPrs => "⇄",
            Section::ReviewNeeded => "◉",
            Section::MyIssues => "○",
            Section::MyDoDIssues => "☑",
            Section::IssueQueue => "☰",
        }
    }

    pub fn is_pr_section(self) -> bool {
        matches!(self, Section::MyPrs | Section::ReviewNeeded)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IssueState {
    #[serde(rename = "OPEN")]
    Open,
    #[serde(rename = "CLOSED")]
    Closed,
    #[serde(rename = "MERGED")]
    Merged,
}

impl IssueState {
    pub fn from_graphql(raw: &str) -> Self {
        match raw.to_ascii_uppercase().as_str() {
            "CLOSED" => IssueState::Closed,
            "MERGED" => IssueState::Merged,
            _ => IssueState::Open,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IssueState::Open => "open",
            IssueState::Closed => "closed",
            IssueState::Merged => "merged",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReviewStatus {
    #[serde(rename = "approved")]
    Approved,
    #[serde(rename = "changes_requested")]
    ChangesRequested,
    #[serde(rename = "pending")]
    Pending,
}

impl ReviewStatus {
    pub fn from_graphql_states<S: AsRef<str>>(states: &[S]) -> Self {
        if states.iter().any(|s| s.as_ref() == "CHANGES_REQUESTED") {
            ReviewStatus::ChangesRequested
        } else if states.iter().any(|s| s.as_ref() == "APPROVED") {
            ReviewStatus::Approved
        } else {
            ReviewStatus::Pending
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            ReviewStatus::Approved => "✔",
            ReviewStatus::ChangesRequested => "✖",
            ReviewStatus::Pending => "◔",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ReviewStatus::Approved => "Approved",
            ReviewStatus::ChangesRequested => "Changes Requested",
            ReviewStatus::Pending => "Pending Review",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemComment {
    pub id: String,
    pub author: String,
    pub body: String,
    #[serde(with = "ts")]
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardItem {
    pub id: String,
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub host: String,
    pub repo: String,
    pub state: IssueState,
    pub is_draft: bool,
    #[serde(with = "ts")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "ts")]
    pub updated_at: DateTime<Utc>,
    pub author: String,
    pub labels: Vec<String>,
    pub section: Section,
    pub comments: Vec<ItemComment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_status: Option<ReviewStatus>,
}

impl DashboardItem {
    pub fn display_host(&self) -> &str {
        self.host
            .strip_prefix("https://")
            .or_else(|| self.host.strip_prefix("http://"))
            .unwrap_or(&self.host)
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use chrono::TimeZone;

    pub fn item(id: &str, section: Section) -> DashboardItem {
        let t = Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap();
        DashboardItem {
            id: id.to_string(),
            number: 1,
            title: format!("title {id}"),
            body: String::new(),
            url: format!("https://example.org/{id}"),
            host: "github.com".to_string(),
            repo: "acme/app".to_string(),
            state: IssueState::Open,
            is_draft: false,
            created_at: t,
            updated_at: t,
            author: "alice".to_string(),
            labels: vec![],
            section,
            comments: vec![],
            review_status: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_status_precedence() {
        assert_eq!(
            ReviewStatus::from_graphql_states(&["APPROVED", "CHANGES_REQUESTED"]),
            ReviewStatus::ChangesRequested
        );
        assert_eq!(
            ReviewStatus::from_graphql_states(&["COMMENTED", "APPROVED"]),
            ReviewStatus::Approved
        );
        assert_eq!(
            ReviewStatus::from_graphql_states::<&str>(&[]),
            ReviewStatus::Pending
        );
    }

    #[test]
    fn state_parsing_is_case_insensitive_and_defaults_open() {
        assert_eq!(IssueState::from_graphql("merged"), IssueState::Merged);
        assert_eq!(IssueState::from_graphql("CLOSED"), IssueState::Closed);
        assert_eq!(IssueState::from_graphql("weird"), IssueState::Open);
    }

    #[test]
    fn display_host_strips_scheme() {
        let mut i = testing::item("a", Section::MyPrs);
        i.host = "https://github.example.org".into();
        assert_eq!(i.display_host(), "github.example.org");
    }
}
