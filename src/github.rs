use std::process::Stdio;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::config::{IssueQueueSettings, MyIssuesSettings};
use crate::model::{DashboardItem, IssueState, ItemComment, ReviewStatus, Section};

const SEARCH_QUERY: &str = r#"
query($query: String!, $first: Int!, $after: String) {
  search(query: $query, type: ISSUE, first: $first, after: $after) {
    nodes {
      __typename
      ... on PullRequest {
        number
        title
        body
        url
        state
        isDraft
        createdAt
        updatedAt
        author { login }
        labels(first: 10) { nodes { name } }
        repository { nameWithOwner }
        reviews(last: 10) { nodes { state } }
        comments(last: 50) { nodes { id author { login } body createdAt } }
      }
      ... on Issue {
        number
        title
        body
        url
        state
        createdAt
        updatedAt
        author { login }
        labels(first: 10) { nodes { name } }
        repository { nameWithOwner }
        comments(last: 50) { nodes { id author { login } body createdAt } }
      }
    }
    pageInfo { hasNextPage endCursor }
  }
}
"#;

const SECTION_QUERIES: [(&str, Section); 3] = [
    ("is:pr is:open author:@me archived:false", Section::MyPrs),
    (
        "is:pr is:open review-requested:@me archived:false",
        Section::ReviewNeeded,
    ),
    (
        "is:issue is:open assignee:@me archived:false",
        Section::MyIssues,
    ),
];

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_ATTEMPTS: u32 = 3;
const PAGE_SIZE: u32 = 50;

#[derive(Debug, thiserror::Error)]
pub enum GhError {
    #[error("could not run `gh` ({0}). Is the GitHub CLI installed and on PATH?")]
    Spawn(String),
    #[error("{message}")]
    Failed {
        host: String,
        status: Option<u16>,
        message: String,
    },
    #[error("GraphQL errors: {0}")]
    Query(String),
    #[error("GraphQL response missing data")]
    MissingData,
    #[error("invalid response: {0}")]
    Decode(String),
}

impl GhError {
    fn is_retryable(&self) -> bool {
        match self {
            GhError::Failed {
                status: Some(s), ..
            } => matches!(s, 429 | 502 | 503),
            GhError::Failed {
                status: None,
                message,
                ..
            } => {
                let m = message.to_ascii_lowercase();
                [
                    "timed out",
                    "timeout",
                    "connection reset",
                    "connection refused",
                    "network is unreachable",
                    "no route to host",
                ]
                .iter()
                .any(|needle| m.contains(needle))
            }
            _ => false,
        }
    }
}

/// Abstraction over "run one GraphQL request against a host" so the paging / mapping logic can be
/// tested without spawning `gh`.
pub trait GraphQlRunner: Send + Sync {
    fn run(
        &self,
        host: &str,
        body: &str,
    ) -> impl std::future::Future<Output = Result<String, GhError>> + Send;
}

/// Runs `gh api graphql --hostname <host> --input -`, reusing gh's auth (keychain / hosts.yml).
#[derive(Debug, Default, Clone, Copy)]
pub struct GhCli;

impl GraphQlRunner for GhCli {
    async fn run(&self, host: &str, body: &str) -> Result<String, GhError> {
        let mut child = Command::new("gh")
            .args(["api", "graphql", "--hostname", host, "--input", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| GhError::Spawn(e.to_string()))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(body.as_bytes())
                .await
                .map_err(|e| GhError::Spawn(e.to_string()))?;
        }

        let output = tokio::time::timeout(REQUEST_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| GhError::Failed {
                host: host.to_string(),
                status: None,
                message: "request timed out".to_string(),
            })?
            .map_err(|e| GhError::Spawn(e.to_string()))?;

        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        Err(classify_failure(host, &stderr, &stdout))
    }
}

pub fn classify_failure(host: &str, stderr: &str, stdout: &str) -> GhError {
    let status = parse_http_status(stderr);
    let mut message = stderr.trim().to_string();
    if message.is_empty() {
        message = stdout.trim().chars().take(200).collect();
    }
    let lower = message.to_ascii_lowercase();
    if status == Some(401)
        || lower.contains("not logged in")
        || lower.contains("auth login")
        || lower.contains("authentication")
    {
        message = format!(
            "{} — run: gh auth login --hostname {host}",
            first_line(&message)
        );
    }
    GhError::Failed {
        host: host.to_string(),
        status,
        message: message.chars().take(300).collect(),
    }
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or(s)
}

/// gh prints e.g. `gh: Bad credentials (HTTP 401)` or `HTTP 502: Bad Gateway`.
fn parse_http_status(stderr: &str) -> Option<u16> {
    let idx = stderr.find("HTTP ")?;
    let digits: String = stderr[idx + 5..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok().filter(|s| (100..600).contains(s))
}

// ---------- wire types ----------

#[derive(Debug, Deserialize)]
struct SearchResponse {
    data: Option<SearchData>,
    #[serde(default)]
    errors: Vec<GqlError>,
}

#[derive(Debug, Deserialize)]
struct GqlError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct SearchData {
    search: Search,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search {
    nodes: Vec<Option<Node>>,
    page_info: PageInfo,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "__typename")]
enum Node {
    PullRequest(Pr),
    Issue(Issue),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pr {
    number: u64,
    title: String,
    #[serde(default)]
    body: String,
    url: String,
    state: String,
    #[serde(default)]
    is_draft: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    author: Option<Actor>,
    labels: Connection<Label>,
    repository: Repository,
    reviews: Connection<Review>,
    comments: Connection<Comment>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    number: u64,
    title: String,
    #[serde(default)]
    body: String,
    url: String,
    state: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    author: Option<Actor>,
    labels: Connection<Label>,
    repository: Repository,
    comments: Connection<Comment>,
}

#[derive(Debug, Deserialize)]
struct Connection<T> {
    nodes: Vec<T>,
}

#[derive(Debug, Deserialize)]
struct Actor {
    login: String,
}

#[derive(Debug, Deserialize)]
struct Label {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repository {
    name_with_owner: String,
}

#[derive(Debug, Deserialize)]
struct Review {
    state: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    id: String,
    author: Option<Actor>,
    #[serde(default)]
    body: String,
    created_at: DateTime<Utc>,
}

fn comments_newest_first(nodes: Vec<Comment>) -> Vec<ItemComment> {
    nodes
        .into_iter()
        .rev()
        .map(|c| ItemComment {
            id: c.id,
            author: c.author.map(|a| a.login).unwrap_or_default(),
            body: c.body,
            created_at: c.created_at,
        })
        .collect()
}

fn map_nodes(host: &str, section: Section, nodes: Vec<Option<Node>>) -> Vec<DashboardItem> {
    let mut items = Vec::new();
    for node in nodes.into_iter().flatten() {
        match node {
            Node::PullRequest(pr) => {
                let states: Vec<&str> = pr.reviews.nodes.iter().map(|r| r.state.as_str()).collect();
                let review = ReviewStatus::from_graphql_states(&states);
                items.push(DashboardItem {
                    id: format!("{host}-pr-{}-{}", pr.repository.name_with_owner, pr.number),
                    number: pr.number,
                    title: pr.title,
                    body: pr.body,
                    url: pr.url,
                    host: host.to_string(),
                    repo: pr.repository.name_with_owner,
                    state: IssueState::from_graphql(&pr.state),
                    is_draft: pr.is_draft,
                    created_at: pr.created_at,
                    updated_at: pr.updated_at,
                    author: pr.author.map(|a| a.login).unwrap_or_default(),
                    labels: pr.labels.nodes.into_iter().map(|l| l.name).collect(),
                    section,
                    comments: comments_newest_first(pr.comments.nodes),
                    review_status: Some(review),
                });
            }
            Node::Issue(issue) => {
                let tag = if section == Section::IssueQueue {
                    "issue-queue"
                } else {
                    "issue"
                };
                items.push(DashboardItem {
                    id: format!(
                        "{host}-{tag}-{}-{}",
                        issue.repository.name_with_owner, issue.number
                    ),
                    number: issue.number,
                    title: issue.title,
                    body: issue.body,
                    url: issue.url,
                    host: host.to_string(),
                    repo: issue.repository.name_with_owner,
                    state: IssueState::from_graphql(&issue.state),
                    is_draft: false,
                    created_at: issue.created_at,
                    updated_at: issue.updated_at,
                    author: issue.author.map(|a| a.login).unwrap_or_default(),
                    labels: issue.labels.nodes.into_iter().map(|l| l.name).collect(),
                    section,
                    comments: comments_newest_first(issue.comments.nodes),
                    review_status: None,
                });
            }
            Node::Other => {}
        }
    }
    items
}

// ---------- fetching ----------

async fn run_with_retry<R: GraphQlRunner>(
    runner: &R,
    host: &str,
    body: &str,
) -> Result<String, GhError> {
    let mut attempt = 0;
    loop {
        match runner.run(host, body).await {
            Ok(out) => return Ok(out),
            Err(e) if e.is_retryable() && attempt + 1 < MAX_ATTEMPTS => {
                tokio::time::sleep(Duration::from_millis(250 * (1u64 << attempt))).await;
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn fetch_section<R: GraphQlRunner>(
    runner: &R,
    host: &str,
    search: &str,
    section: Section,
) -> Result<Vec<DashboardItem>, GhError> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut variables = json!({ "query": search, "first": PAGE_SIZE });
        if let Some(c) = &cursor {
            variables["after"] = json!(c);
        }
        let body = json!({ "query": SEARCH_QUERY, "variables": variables }).to_string();
        let raw = run_with_retry(runner, host, &body).await?;

        let resp: SearchResponse =
            serde_json::from_str(&raw).map_err(|e| GhError::Decode(e.to_string()))?;
        if !resp.errors.is_empty() && resp.data.is_none() {
            let msg = resp
                .errors
                .iter()
                .map(|e| e.message.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            return Err(GhError::Query(msg.chars().take(200).collect()));
        }
        let search = resp.data.ok_or(GhError::MissingData)?.search;
        items.extend(map_nodes(host, section, search.nodes));
        match (search.page_info.has_next_page, search.page_info.end_cursor) {
            (true, Some(c)) => cursor = Some(c),
            _ => break,
        }
    }
    Ok(items)
}

/// Fetches every section for one host. Sections are queried concurrently; section order in the
/// result is deterministic.
pub async fn fetch_all<R: GraphQlRunner>(
    runner: &R,
    host: &str,
    my_issues: Option<&MyIssuesSettings>,
    issue_queue: Option<&IssueQueueSettings>,
) -> Result<Vec<DashboardItem>, GhError> {
    let mut queries: Vec<(String, Section)> = SECTION_QUERIES
        .iter()
        .map(|(q, s)| (q.to_string(), *s))
        .collect();
    if let Some(m) = my_issues.filter(|m| m.host == host && !m.repository.is_empty()) {
        queries.push((m.search_query(), Section::MyDoDIssues));
    }
    if let Some(q) = issue_queue.filter(|q| q.host == host && !q.repository.is_empty()) {
        let s = q.search_query();
        if !s.is_empty() {
            queries.push((s, Section::IssueQueue));
        }
    }

    let results = futures::future::join_all(
        queries
            .iter()
            .map(|(q, section)| fetch_section(runner, host, q, *section)),
    )
    .await;

    let mut all = Vec::new();
    for r in results {
        all.extend(r?);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Scripted {
        responses: Mutex<Vec<Result<String, GhError>>>,
        bodies: Mutex<Vec<String>>,
    }

    impl Scripted {
        fn new(mut responses: Vec<Result<String, GhError>>) -> Self {
            responses.reverse();
            Self {
                responses: Mutex::new(responses),
                bodies: Mutex::new(vec![]),
            }
        }
    }

    impl GraphQlRunner for Scripted {
        async fn run(&self, _host: &str, body: &str) -> Result<String, GhError> {
            self.bodies.lock().unwrap().push(body.to_string());
            self.responses
                .lock()
                .unwrap()
                .pop()
                .expect("unexpected request")
        }
    }

    const PR_PAGE: &str = r#"{"data":{"search":{"nodes":[
      {"__typename":"PullRequest","number":7,"title":"Fix","body":"b","url":"https://h/7",
       "state":"OPEN","isDraft":true,"createdAt":"2026-12-01T10:00:00Z","updatedAt":"2026-12-02T10:00:00Z",
       "author":{"login":"alice"},"labels":{"nodes":[{"name":"bug"}]},
       "repository":{"nameWithOwner":"acme/app"},
       "reviews":{"nodes":[{"state":"COMMENTED"},{"state":"APPROVED"}]},
       "comments":{"nodes":[
          {"id":"c1","author":{"login":"x"},"body":"old","createdAt":"2026-12-01T11:00:00Z"},
          {"id":"c2","author":null,"body":"new","createdAt":"2026-12-02T11:00:00Z"}]}},
      null,
      {"__typename":"Repository"}
    ],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}"#;

    const ISSUE_PAGE: &str = r#"{"data":{"search":{"nodes":[
      {"__typename":"Issue","number":3,"title":"Bug","body":"","url":"https://h/3",
       "state":"OPEN","createdAt":"2026-12-01T10:00:00Z","updatedAt":"2026-12-01T10:00:00Z",
       "author":{"login":"bob"},"labels":{"nodes":[]},
       "repository":{"nameWithOwner":"acme/app"},"comments":{"nodes":[]}}
    ],"pageInfo":{"hasNextPage":true,"endCursor":"CUR1"}}}}"#;

    const EMPTY_PAGE: &str =
        r#"{"data":{"search":{"nodes":[],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}"#;

    #[tokio::test]
    async fn maps_pull_requests() {
        let runner = Scripted::new(vec![Ok(PR_PAGE.to_string())]);
        let items = fetch_section(&runner, "github.com", "q", Section::MyPrs)
            .await
            .unwrap();
        assert_eq!(items.len(), 1);
        let pr = &items[0];
        assert_eq!(pr.id, "github.com-pr-acme/app-7");
        assert!(pr.is_draft);
        assert_eq!(pr.review_status, Some(ReviewStatus::Approved));
        assert_eq!(pr.author, "alice");
        assert_eq!(pr.labels, vec!["bug"]);
        assert_eq!(pr.comments[0].id, "c2");
        assert_eq!(pr.comments[0].author, "");
        assert_eq!(pr.comments[1].id, "c1");
    }

    #[tokio::test]
    async fn paginates_and_tags_issue_queue_ids() {
        let runner = Scripted::new(vec![Ok(ISSUE_PAGE.to_string()), Ok(EMPTY_PAGE.to_string())]);
        let items = fetch_section(&runner, "h", "q", Section::IssueQueue)
            .await
            .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "h-issue-queue-acme/app-3");
        assert_eq!(items[0].review_status, None);

        let bodies = runner.bodies.lock().unwrap();
        assert_eq!(bodies.len(), 2);
        let first: serde_json::Value = serde_json::from_str(&bodies[0]).unwrap();
        let second: serde_json::Value = serde_json::from_str(&bodies[1]).unwrap();
        assert!(first["variables"].get("after").is_none());
        assert_eq!(first["variables"]["first"], 50);
        assert_eq!(second["variables"]["after"], "CUR1");
    }

    #[tokio::test]
    async fn graphql_errors_without_data_fail() {
        let runner = Scripted::new(vec![Ok(r#"{"errors":[{"message":"boom"}]}"#.to_string())]);
        let err = fetch_section(&runner, "h", "q", Section::MyPrs)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("boom"), "{err}");
    }

    #[tokio::test(start_paused = true)]
    async fn retries_transient_http_errors() {
        let transient = || GhError::Failed {
            host: "h".into(),
            status: Some(502),
            message: "HTTP 502".into(),
        };
        let runner = Scripted::new(vec![
            Err(transient()),
            Err(transient()),
            Ok(EMPTY_PAGE.to_string()),
        ]);
        let items = fetch_section(&runner, "h", "q", Section::MyPrs)
            .await
            .unwrap();
        assert!(items.is_empty());
        assert_eq!(runner.bodies.lock().unwrap().len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_retry_auth_errors() {
        let runner = Scripted::new(vec![Err(classify_failure(
            "h",
            "gh: Bad credentials (HTTP 401)",
            "",
        ))]);
        let err = fetch_section(&runner, "h", "q", Section::MyPrs)
            .await
            .unwrap_err();
        assert_eq!(runner.bodies.lock().unwrap().len(), 1);
        assert!(
            err.to_string().contains("gh auth login --hostname h"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn fetch_all_adds_optional_sections_only_for_their_host() {
        let my = MyIssuesSettings {
            host: "h".into(),
            repository: "a/b".into(),
            exclude_labels: vec![],
        };
        let queue = IssueQueueSettings {
            host: "other".into(),
            repository: "a/b".into(),
            include_labels: vec!["x".into()],
        };
        let runner = Scripted::new(vec![
            Ok(EMPTY_PAGE.to_string()),
            Ok(EMPTY_PAGE.to_string()),
            Ok(EMPTY_PAGE.to_string()),
            Ok(EMPTY_PAGE.to_string()),
        ]);
        fetch_all(&runner, "h", Some(&my), Some(&queue))
            .await
            .unwrap();
        assert_eq!(runner.bodies.lock().unwrap().len(), 4);
    }

    #[test]
    fn http_status_parsing() {
        assert_eq!(
            parse_http_status("gh: Bad credentials (HTTP 401)"),
            Some(401)
        );
        assert_eq!(parse_http_status("HTTP 502: Bad Gateway"), Some(502));
        assert_eq!(parse_http_status("nothing"), None);
    }
}
