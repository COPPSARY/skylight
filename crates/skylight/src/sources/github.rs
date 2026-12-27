//! GitHub pull request activity tracking via the `gh` CLI.
//!
//! Integrates with Skylight's background worker channel, Alerts settings page,
//! and status notification cards. Off by default. It never requests, reads,
//! prints, or stores GitHub authentication tokens—all API requests go through
//! the user's existing `gh` session (`gh api graphql --input -`).
//!
//! # Known polling limitations
//! - Review requests that are both added and removed between two polls on a PR
//!   that was not already in the user's `review-requested:@me` set cannot be
//!   observed via polling.
//! - GitHub's GraphQL API does not reliably preserve which team/CODEOWNERS rule
//!   caused an individual user review request, so a team request removed and
//!   re-added between polls while the PR stays in `review-requested:@me` cannot
//!   be reliably attributed to the viewer without org-team queries.
//! - Very busy PRs with more than `CONTEXTS_LIMIT` checks, `REVIEWS_LIMIT`
//!   reviews, or `TIMELINE_LIMIT` review-request timeline events between polls
//!   can truncate the oldest events; `Snapshot.truncation` and per-PR flags
//!   surface this explicitly.
//! - `statusCheckRollup.contexts(first: 30)` reads the first 30 contexts (not
//!   the last 30). When `checks_truncated` is true and `rollup_state` reports a
//!   failure not visible in those 30 contexts, a synthetic rollup failure alert
//!   is emitted.
//! - GitHub Actions reruns create a new `CheckRun.id`, and `StatusContext`
//!   updates create a new `StatusContext.id`, so both are detected on the same
//!   commit. An in-place `CheckRun` update that finishes with the exact same
//!   `id` and `outcome` on the same commit is not re-emitted (omitting
//!   `completedAt` from the dedupe key avoids duplicates if it is backfilled).
//! - Merged PR discovery relies on a time-windowed search plus a batched
//!   `nodes(ids: ...)` fallback for previously tracked PRs that disappeared
//!   from the open-PR search.
//! - If `gh` spawns a grandchild process that inherits stdout/stderr pipes and
//!   outlives a timeout kill of the direct child, the detached reader thread
//!   can linger until that grandchild exits (the caller still returns promptly
//!   due to `recv_timeout`).

use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
#[cfg(target_os = "macos")]
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Conservative adaptive polling intervals.
pub const INTERVAL_PENDING: Duration = Duration::from_secs(2 * 60);
pub const INTERVAL_ACTIVE: Duration = Duration::from_secs(5 * 60);
pub const INTERVAL_IDLE: Duration = Duration::from_secs(15 * 60);
pub const INTERVAL_MIN_SLOW: Duration = Duration::from_secs(10 * 60);
pub const INTERVAL_MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);
pub const INTERVAL_RATE_LIMIT_FLOOR: Duration = Duration::from_secs(10 * 60);

/// GraphQL remaining-point thresholds.
pub const RATE_LIMIT_SLOW: u32 = 200;
pub const RATE_LIMIT_PAUSE: u32 = 50;

/// Clock-skew overlap subtracted from the `merged` search watermark.
const MERGED_OVERLAP_SECS: u64 = 5 * 60;
/// Maximum lookback window for the `merged` search query.
const MERGED_MAX_LOOKBACK_SECS: u64 = 24 * 60 * 60;
/// Maximum subprocess runtime for a single `gh` call.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum bytes read from stdout or stderr of a single `gh` call.
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
/// Maximum entries kept in bounded deduplication sets.
const MAX_SEEN_IDS: usize = 1_000;
/// Maximum node IDs sent in a single `nodes(ids: ...)` fallback call.
const MAX_FALLBACK_IDS: usize = 50;

/// GraphQL connection page sizes (kept compact to minimize point cost).
#[allow(dead_code)]
pub const AUTHORED_LIMIT: usize = 15;
#[allow(dead_code)]
pub const REQUESTED_LIMIT: usize = 15;
#[allow(dead_code)]
pub const MERGED_LIMIT: usize = 10;
#[allow(dead_code)]
pub const CONTEXTS_LIMIT: usize = 30;
#[allow(dead_code)]
pub const REVIEWS_LIMIT: usize = 10;
#[allow(dead_code)]
pub const TIMELINE_LIMIT: usize = 10;

/// Single GraphQL query fetching viewer login, rate limit cost/remaining,
/// open authored PRs (with individual checks and reviews), open
/// review-requested PRs (with request/removal timeline items), and recently
/// merged authored PRs.
///
/// Uses `id` (node ID) rather than deprecated `databaseId` on `CheckRun` and
/// `StatusContext`.
pub const MAIN_QUERY: &str = r#"query($openAuthor: String!, $reviewReq: String!, $mergedSince: String!) {
  rateLimit {
    cost
    remaining
    resetAt
    limit
    used
    nodeCount
  }
  viewer {
    login
  }
  authored: search(query: $openAuthor, type: ISSUE, first: 15) {
    pageInfo { hasNextPage }
    nodes {
      ... on PullRequest {
        id
        number
        title
        url
        state
        merged
        mergedAt
        updatedAt
        repository { nameWithOwner }
        headRefOid
        commits(last: 1) {
          nodes {
            commit {
              statusCheckRollup {
                state
                contexts(first: 30) {
                  pageInfo { hasNextPage }
                  nodes {
                    __typename
                    ... on CheckRun {
                      id
                      name
                      status
                      conclusion
                      detailsUrl
                      completedAt
                    }
                    ... on StatusContext {
                      id
                      context
                      state
                      targetUrl
                      createdAt
                    }
                  }
                }
              }
            }
          }
        }
        reviews(last: 10) {
          pageInfo { hasPreviousPage }
          nodes {
            id
            state
            submittedAt
            url
            author { login }
          }
        }
      }
    }
  }
  requested: search(query: $reviewReq, type: ISSUE, first: 15) {
    pageInfo { hasNextPage }
    nodes {
      ... on PullRequest {
        id
        number
        title
        url
        updatedAt
        repository { nameWithOwner }
        author { login }
        timelineItems(itemTypes: [REVIEW_REQUESTED_EVENT, REVIEW_REQUEST_REMOVED_EVENT], last: 10) {
          pageInfo { hasPreviousPage }
          nodes {
            __typename
            ... on ReviewRequestedEvent {
              id
              createdAt
              requestedReviewer {
                __typename
                ... on User { login }
                ... on Team { slug name }
              }
            }
            ... on ReviewRequestRemovedEvent {
              id
              createdAt
              requestedReviewer {
                __typename
                ... on User { login }
                ... on Team { slug name }
              }
            }
          }
        }
      }
    }
  }
  merged: search(query: $mergedSince, type: ISSUE, first: 10) {
    pageInfo { hasNextPage }
    nodes {
      ... on PullRequest {
        id
        number
        title
        url
        state
        merged
        mergedAt
        repository { nameWithOwner }
      }
    }
  }
}"#;

/// Batched fallback query for previously tracked PRs that disappeared from
/// `authored` or `requested` open-PR search results.
pub const NODES_QUERY: &str = r#"query($ids: [ID!]!) {
  rateLimit {
    cost
    remaining
    resetAt
    limit
    used
    nodeCount
  }
  nodes(ids: $ids) {
    __typename
    ... on PullRequest {
      id
      number
      title
      url
      state
      merged
      mergedAt
      updatedAt
      repository { nameWithOwner }
      timelineItems(itemTypes: [REVIEW_REQUESTED_EVENT, REVIEW_REQUEST_REMOVED_EVENT], last: 10) {
        pageInfo { hasPreviousPage }
        nodes {
          __typename
          ... on ReviewRequestedEvent {
            id
            createdAt
            requestedReviewer {
              __typename
              ... on User { login }
              ... on Team { slug name }
            }
          }
          ... on ReviewRequestRemovedEvent {
            id
            createdAt
            requestedReviewer {
              __typename
              ... on User { login }
              ... on Team { slug name }
            }
          }
        }
      }
    }
  }
}"#;

/// User-configurable notification category switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Categories {
    pub checks: bool,
    pub review_requests: bool,
    pub reviews: bool,
    pub merged: bool,
}

impl Default for Categories {
    fn default() -> Self {
        Self { checks: true, review_requests: true, reviews: true, merged: true }
    }
}

/// Rate limit metadata returned by GitHub's GraphQL `rateLimit` field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RateLimit {
    pub cost: u32,
    pub remaining: u32,
    pub limit: u32,
    pub used: u32,
    pub node_count: u32,
    /// UTC epoch seconds when the primary GraphQL rate limit resets.
    pub reset_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    CheckRun,
    StatusContext,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CheckOutcome {
    Pending,
    Success,
    Neutral,
    Skipped,
    Failure,
    TimedOut,
    Cancelled,
    ActionRequired,
    StartupFailure,
    Stale,
    Error,
    Unknown(String),
}

impl CheckOutcome {
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending)
    }

    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success)
    }

    pub fn is_failure(&self) -> bool {
        matches!(
            self,
            Self::Failure
                | Self::TimedOut
                | Self::Cancelled
                | Self::ActionRequired
                | Self::StartupFailure
                | Self::Error
        )
    }

    fn tag(&self) -> String {
        match self {
            Self::Pending => "pending".into(),
            Self::Success => "success".into(),
            Self::Neutral => "neutral".into(),
            Self::Skipped => "skipped".into(),
            Self::Failure => "failure".into(),
            Self::TimedOut => "timed_out".into(),
            Self::Cancelled => "cancelled".into(),
            Self::ActionRequired => "action_required".into(),
            Self::StartupFailure => "startup_failure".into(),
            Self::Stale => "stale".into(),
            Self::Error => "error".into(),
            Self::Unknown(s) => format!("unknown:{s}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckItem {
    /// GraphQL node ID (`CheckRun.id` or `StatusContext.id`).
    pub id: String,
    pub kind: CheckKind,
    pub name: String,
    pub outcome: CheckOutcome,
    /// Optional validated `https://` details URL.
    pub url: Option<String>,
    pub timestamp: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewState {
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
    Pending,
    Unknown(String),
}

impl ReviewState {
    fn from_str(s: &str) -> Self {
        match s {
            "APPROVED" => Self::Approved,
            "CHANGES_REQUESTED" => Self::ChangesRequested,
            "COMMENTED" => Self::Commented,
            "DISMISSED" => Self::Dismissed,
            "PENDING" => Self::Pending,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewItem {
    pub id: String,
    pub state: ReviewState,
    pub author: Option<String>,
    pub submitted_at: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reviewer {
    User(String),
    Team { slug: Option<String>, name: Option<String> },
    Other,
}

impl Reviewer {
    fn matches_user(&self, login: &str) -> bool {
        matches!(self, Self::User(u) if u.eq_ignore_ascii_case(login))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestEventKind {
    Requested,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewRequestEvent {
    pub id: String,
    pub kind: RequestEventKind,
    pub reviewer: Reviewer,
    pub created_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub id: String,
    pub number: u64,
    pub repo: String,
    pub title: String,
    pub url: String,
    pub state: PrState,
    pub merged: bool,
    pub merged_at: Option<String>,
    pub updated_at: Option<String>,
    pub author: Option<String>,
    pub head_oid: Option<String>,
    /// Aggregate rollup state when returned by GitHub (`PENDING`, `SUCCESS`, etc.).
    pub rollup_state: Option<CheckOutcome>,
    /// True when GitHub indicated more than `CONTEXTS_LIMIT` check contexts exist.
    pub checks_truncated: bool,
    /// True when GitHub indicated more than `REVIEWS_LIMIT` reviews exist.
    pub reviews_truncated: bool,
    /// True when GitHub indicated more than `TIMELINE_LIMIT` review-request timeline events exist.
    pub timeline_truncated: bool,
    pub checks: Vec<CheckItem>,
    pub reviews: Vec<ReviewItem>,
    pub request_events: Vec<ReviewRequestEvent>,
}

impl PullRequest {
    pub fn has_pending_checks(&self) -> bool {
        self.checks.iter().any(|c| c.outcome.is_pending())
            || matches!(self.rollup_state, Some(CheckOutcome::Pending))
    }
}

/// Summary of any GraphQL connections that reported truncation on a poll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Truncation {
    pub authored: bool,
    pub requested: bool,
    pub merged: bool,
    pub checks: bool,
    pub reviews: bool,
    pub timeline: bool,
}

impl Truncation {
    pub fn any(self) -> bool {
        self.authored
            || self.requested
            || self.merged
            || self.checks
            || self.reviews
            || self.timeline
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub viewer: Option<String>,
    pub rate_limit: Option<RateLimit>,
    pub authored: Vec<PullRequest>,
    pub requested: Vec<PullRequest>,
    pub merged: Vec<PullRequest>,
    /// Results from the optional `nodes(ids: ...)` fallback lookup.
    pub resolved_missing: Vec<PullRequest>,
    /// Which GraphQL connections hit their page limit (`hasNextPage` / `hasPreviousPage`).
    pub truncation: Truncation,
    /// True if `data.authored` was missing or null (e.g., partial GraphQL error).
    pub authored_missing: bool,
    /// True if `data.requested` was missing or null (e.g., partial GraphQL error).
    pub requested_missing: bool,
    /// True if `data.merged` was missing or null (e.g., partial GraphQL error).
    pub merged_missing: bool,
    /// True if a `nodes(ids: ...)` fallback lookup was attempted and failed transiently.
    pub fallback_failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlertKind {
    CheckPassed { name: String, outcome: CheckOutcome },
    CheckFailed { name: String, outcome: CheckOutcome },
    ReviewRequested,
    ReviewRequestRemoved,
    ReviewSubmitted { reviewer: Option<String>, state: ReviewState },
    Merged,
}

impl AlertKind {
    pub fn category_enabled(&self, categories: Categories) -> bool {
        match self {
            Self::CheckPassed { .. } | Self::CheckFailed { .. } => categories.checks,
            Self::ReviewRequested | Self::ReviewRequestRemoved => categories.review_requests,
            Self::ReviewSubmitted { .. } => categories.reviews,
            Self::Merged => categories.merged,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrAlert {
    pub dedupe_key: String,
    pub pr_id: String,
    pub repo: String,
    pub number: u64,
    pub title: String,
    /// Always a validated `https://` URL.
    pub url: String,
    pub kind: AlertKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GhError {
    MissingCli,
    NotAuthenticated(String),
    RateLimited { message: String, reset_at: Option<u64> },
    Timeout(Duration),
    CommandFailed(String),
    BadResponse(String),
}

impl GhError {
    pub fn user_message(&self) -> String {
        match self {
            Self::MissingCli => "Install the GitHub CLI (gh) from cli.github.com".into(),
            Self::NotAuthenticated(_) => "Run `gh auth login` in a terminal to sign in".into(),
            Self::RateLimited { message, .. } => format!("GitHub rate limit reached: {message}"),
            Self::Timeout(d) => format!("GitHub CLI timed out after {}s", d.as_secs()),
            Self::CommandFailed(msg) => format!("GitHub CLI failed: {msg}"),
            Self::BadResponse(msg) => format!("Could not read GitHub response: {msg}"),
        }
    }
}

/// Builds the JSON payload sent to `gh api graphql --input -`.
pub fn build_main_request(last_poll_epoch: Option<u64>, now_epoch: u64) -> Value {
    let since = merged_since_epoch(last_poll_epoch, now_epoch);
    let merged_since = format!(
        "is:pr is:merged author:@me merged:>={} sort:updated-desc",
        format_iso8601(since)
    );
    json!({
        "query": MAIN_QUERY,
        "variables": {
            "openAuthor": "is:pr is:open author:@me sort:updated-desc",
            "reviewReq": "is:pr is:open review-requested:@me sort:updated-desc",
            "mergedSince": merged_since,
        }
    })
}

/// Builds the JSON payload for the batched `nodes(ids: ...)` fallback query.
pub fn build_nodes_request(ids: &[String]) -> Value {
    let limited: Vec<&str> = ids.iter().take(MAX_FALLBACK_IDS).map(String::as_str).collect();
    json!({
        "query": NODES_QUERY,
        "variables": {
            "ids": limited,
        }
    })
}

/// Computes the `merged:>=` watermark with a small overlap for clock skew.
pub fn merged_since_epoch(last_poll_epoch: Option<u64>, now_epoch: u64) -> u64 {
    let floor = now_epoch.saturating_sub(MERGED_MAX_LOOKBACK_SECS);
    match last_poll_epoch {
        Some(prev) => prev.saturating_sub(MERGED_OVERLAP_SECS).max(floor).min(now_epoch),
        None => now_epoch.saturating_sub(MERGED_OVERLAP_SECS),
    }
}

/// Sanitizes external GitHub display text by collapsing whitespace/newlines,
/// capping length, and neutralizing control/bidirectional characters.
pub fn sanitize_text(raw: &str, max_chars: usize) -> String {
    super::plugins::plain(raw, max_chars)
}

/// Only allows `https://` URLs to be surfaced for opening in a browser.
pub fn safe_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://")
        && trimmed.len() > "https://".len()
        && !trimmed.chars().any(char::is_control)
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

/// Parses a `MAIN_QUERY` JSON response from `gh api graphql`.
pub fn parse_main_response(raw: &str) -> Result<Snapshot, GhError> {
    let root: Value = serde_json::from_str(raw)
        .map_err(|e| GhError::BadResponse(format!("invalid JSON: {e}")))?;
    check_graphql_errors(&root)?;
    let data = root
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| GhError::BadResponse("missing data object".into()))?;

    let viewer = data
        .get("viewer")
        .and_then(|v| v.get("login"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let rate_limit = data.get("rateLimit").and_then(parse_rate_limit);
    let authored_conn = parse_search_connection(data.get("authored"));
    let requested_conn = parse_search_connection(data.get("requested"));
    let merged_conn = parse_search_connection(data.get("merged"));

    let truncation = Truncation {
        authored: authored_conn.truncated,
        requested: requested_conn.truncated,
        merged: merged_conn.truncated,
        checks: authored_conn.nodes.iter().any(|p| p.checks_truncated),
        reviews: authored_conn.nodes.iter().any(|p| p.reviews_truncated),
        timeline: requested_conn.nodes.iter().any(|p| p.timeline_truncated),
    };

    Ok(Snapshot {
        viewer,
        rate_limit,
        authored: authored_conn.nodes,
        requested: requested_conn.nodes,
        merged: merged_conn.nodes,
        resolved_missing: Vec::new(),
        truncation,
        authored_missing: !authored_conn.present,
        requested_missing: !requested_conn.present,
        merged_missing: !merged_conn.present,
        fallback_failed: false,
    })
}

/// Parses a `NODES_QUERY` JSON response and returns resolved PRs plus optional rate limit.
pub fn parse_nodes_response(raw: &str) -> Result<(Vec<PullRequest>, Option<RateLimit>), GhError> {
    let root: Value = serde_json::from_str(raw)
        .map_err(|e| GhError::BadResponse(format!("invalid JSON: {e}")))?;
    check_graphql_errors(&root)?;
    let data = root
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| GhError::BadResponse("missing data object".into()))?;

    let rate_limit = data.get("rateLimit").and_then(parse_rate_limit);
    let mut prs = Vec::new();
    if let Some(nodes) = data.get("nodes").and_then(Value::as_array) {
        for node in nodes {
            if node.is_null() {
                continue;
            }
            if node.get("__typename").and_then(Value::as_str) == Some("PullRequest") {
                if let Some(pr) = parse_pr(node) {
                    prs.push(pr);
                }
            }
        }
    }
    Ok((prs, rate_limit))
}

fn check_graphql_errors(root: &Value) -> Result<(), GhError> {
    let Some(errors) = root.get("errors").and_then(Value::as_array) else {
        return Ok(());
    };
    if errors.is_empty() {
        return Ok(());
    }
    let reset_at = root
        .get("data")
        .and_then(|d| d.get("rateLimit"))
        .and_then(parse_rate_limit)
        .and_then(|rl| rl.reset_at);
    let mut first_msg = None;
    let mut auth_msg = None;
    for err in errors {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("GraphQL error")
            .to_owned();
        if first_msg.is_none() {
            first_msg = Some(msg.clone());
        }
        let kind = err.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "RATE_LIMITED" || is_rate_limit_message(&msg) {
            return Err(GhError::RateLimited { message: sanitize_text(&msg, 120), reset_at });
        }
        if auth_msg.is_none() && is_auth_message(&msg) {
            auth_msg = Some(sanitize_text(&msg, 120));
        }
    }
    if let Some(msg) = auth_msg {
        return Err(GhError::NotAuthenticated(msg));
    }
    // Partial errors alongside valid `data` are tolerated only when data is present
    // and no entry reported rate limiting or authentication failure.
    if root.get("data").is_some_and(Value::is_object) {
        return Ok(());
    }
    Err(GhError::BadResponse(
        first_msg.unwrap_or_else(|| "GraphQL error".into()),
    ))
}

fn parse_rate_limit(v: &Value) -> Option<RateLimit> {
    let obj = v.as_object()?;
    Some(RateLimit {
        cost: obj.get("cost").and_then(Value::as_u64).unwrap_or(0) as u32,
        remaining: obj.get("remaining").and_then(Value::as_u64).unwrap_or(0) as u32,
        limit: obj.get("limit").and_then(Value::as_u64).unwrap_or(0) as u32,
        used: obj.get("used").and_then(Value::as_u64).unwrap_or(0) as u32,
        node_count: obj.get("nodeCount").and_then(Value::as_u64).unwrap_or(0) as u32,
        reset_at: obj.get("resetAt").and_then(Value::as_str).and_then(parse_iso8601),
    })
}

struct ParsedSearch {
    nodes: Vec<PullRequest>,
    present: bool,
    truncated: bool,
}

fn parse_search_connection(search: Option<&Value>) -> ParsedSearch {
    let Some(obj) = search.and_then(Value::as_object) else {
        return ParsedSearch { nodes: Vec::new(), present: false, truncated: false };
    };
    let Some(nodes) = obj.get("nodes").and_then(Value::as_array) else {
        return ParsedSearch { nodes: Vec::new(), present: false, truncated: false };
    };
    let truncated = obj
        .get("pageInfo")
        .and_then(|p| p.get("hasNextPage"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    ParsedSearch {
        nodes: nodes.iter().filter_map(parse_pr).collect(),
        present: true,
        truncated,
    }
}

fn parse_pr(v: &Value) -> Option<PullRequest> {
    let id = v.get("id").and_then(Value::as_str)?.to_owned();
    let number = v.get("number").and_then(Value::as_u64)?;
    let title = sanitize_text(v.get("title").and_then(Value::as_str).unwrap_or(""), 160);
    let url = safe_url(v.get("url").and_then(Value::as_str)?)?;
    let repo = sanitize_text(
        v.get("repository")
            .and_then(|r| r.get("nameWithOwner"))
            .and_then(Value::as_str)
            .unwrap_or(""),
        120,
    );
    let merged = v.get("merged").and_then(Value::as_bool).unwrap_or(false);
    let state = match v.get("state").and_then(Value::as_str) {
        Some("MERGED") => PrState::Merged,
        Some("CLOSED") if merged => PrState::Merged,
        Some("CLOSED") => PrState::Closed,
        _ if merged => PrState::Merged,
        _ => PrState::Open,
    };
    let head_oid = v.get("headRefOid").and_then(Value::as_str).map(str::to_owned);
    let (rollup_state, checks_truncated, checks) = parse_checks(v);
    let (reviews_truncated, reviews) = parse_reviews(v);
    let (timeline_truncated, request_events) = parse_request_events(v);

    Some(PullRequest {
        id,
        number,
        repo,
        title,
        url,
        state,
        merged: merged || state == PrState::Merged,
        merged_at: v.get("mergedAt").and_then(Value::as_str).map(str::to_owned),
        updated_at: v.get("updatedAt").and_then(Value::as_str).map(str::to_owned),
        author: v
            .get("author")
            .and_then(|a| a.get("login"))
            .and_then(Value::as_str)
            .map(|s| sanitize_text(s, 64)),
        head_oid,
        rollup_state,
        checks_truncated,
        reviews_truncated,
        timeline_truncated,
        checks,
        reviews,
        request_events,
    })
}

fn parse_checks(pr: &Value) -> (Option<CheckOutcome>, bool, Vec<CheckItem>) {
    let rollup = pr
        .get("commits")
        .and_then(|c| c.get("nodes"))
        .and_then(Value::as_array)
        .and_then(|nodes| nodes.last())
        .and_then(|n| n.get("commit"))
        .and_then(|c| c.get("statusCheckRollup"));
    let Some(rollup) = rollup.filter(|r| !r.is_null()) else {
        return (None, false, Vec::new());
    };
    let rollup_state = rollup
        .get("state")
        .and_then(Value::as_str)
        .map(map_status_state);
    let contexts = rollup.get("contexts");
    let truncated = contexts
        .and_then(|c| c.get("pageInfo"))
        .and_then(|p| p.get("hasNextPage"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut items = Vec::new();
    if let Some(nodes) = contexts.and_then(|c| c.get("nodes")).and_then(Value::as_array) {
        for node in nodes {
            if let Some(item) = parse_check_node(node) {
                items.push(item);
            }
        }
    }
    (rollup_state, truncated, items)
}

fn parse_check_node(node: &Value) -> Option<CheckItem> {
    let typename = node.get("__typename").and_then(Value::as_str)?;
    let id = node.get("id").and_then(Value::as_str)?.to_owned();
    match typename {
        "CheckRun" => {
            let name = sanitize_text(node.get("name").and_then(Value::as_str).unwrap_or("check"), 80);
            let status = node.get("status").and_then(Value::as_str).unwrap_or("");
            let conclusion = node.get("conclusion").and_then(Value::as_str);
            let outcome = map_check_run(status, conclusion);
            let url = node.get("detailsUrl").and_then(Value::as_str).and_then(safe_url);
            let timestamp = node.get("completedAt").and_then(Value::as_str).map(str::to_owned);
            Some(CheckItem { id, kind: CheckKind::CheckRun, name, outcome, url, timestamp })
        }
        "StatusContext" => {
            let name = sanitize_text(node.get("context").and_then(Value::as_str).unwrap_or("status"), 80);
            let state = node.get("state").and_then(Value::as_str).unwrap_or("");
            let outcome = map_status_state(state);
            let url = node.get("targetUrl").and_then(Value::as_str).and_then(safe_url);
            let timestamp = node.get("createdAt").and_then(Value::as_str).map(str::to_owned);
            Some(CheckItem { id, kind: CheckKind::StatusContext, name, outcome, url, timestamp })
        }
        _ => None,
    }
}

fn map_check_run(status: &str, conclusion: Option<&str>) -> CheckOutcome {
    if status != "COMPLETED" {
        return CheckOutcome::Pending;
    }
    match conclusion {
        Some("SUCCESS") => CheckOutcome::Success,
        Some("NEUTRAL") => CheckOutcome::Neutral,
        Some("SKIPPED") => CheckOutcome::Skipped,
        Some("FAILURE") => CheckOutcome::Failure,
        Some("TIMED_OUT") => CheckOutcome::TimedOut,
        Some("CANCELLED") => CheckOutcome::Cancelled,
        Some("ACTION_REQUIRED") => CheckOutcome::ActionRequired,
        Some("STARTUP_FAILURE") => CheckOutcome::StartupFailure,
        Some("STALE") => CheckOutcome::Stale,
        Some(other) => CheckOutcome::Unknown(other.to_owned()),
        None => CheckOutcome::Pending,
    }
}

fn map_status_state(state: &str) -> CheckOutcome {
    match state {
        "PENDING" | "EXPECTED" => CheckOutcome::Pending,
        "SUCCESS" => CheckOutcome::Success,
        "FAILURE" => CheckOutcome::Failure,
        "ERROR" => CheckOutcome::Error,
        other => CheckOutcome::Unknown(other.to_owned()),
    }
}

fn parse_reviews(pr: &Value) -> (bool, Vec<ReviewItem>) {
    let Some(reviews) = pr.get("reviews") else {
        return (false, Vec::new());
    };
    let truncated = reviews
        .get("pageInfo")
        .and_then(|p| p.get("hasPreviousPage"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let Some(nodes) = reviews.get("nodes").and_then(Value::as_array) else {
        return (truncated, Vec::new());
    };
    let items = nodes
        .iter()
        .filter_map(|n| {
            let id = n.get("id").and_then(Value::as_str)?.to_owned();
            let state = ReviewState::from_str(n.get("state").and_then(Value::as_str)?);
            let author = n
                .get("author")
                .and_then(|a| a.get("login"))
                .and_then(Value::as_str)
                .map(|s| sanitize_text(s, 64));
            let submitted_at = n.get("submittedAt").and_then(Value::as_str).map(str::to_owned);
            let url = n.get("url").and_then(Value::as_str).and_then(safe_url);
            Some(ReviewItem { id, state, author, submitted_at, url })
        })
        .collect();
    (truncated, items)
}

fn parse_request_events(pr: &Value) -> (bool, Vec<ReviewRequestEvent>) {
    let Some(timeline) = pr.get("timelineItems") else {
        return (false, Vec::new());
    };
    let truncated = timeline
        .get("pageInfo")
        .and_then(|p| p.get("hasPreviousPage"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let Some(nodes) = timeline.get("nodes").and_then(Value::as_array) else {
        return (truncated, Vec::new());
    };
    let items = nodes
        .iter()
        .filter_map(|n| {
            let kind = match n.get("__typename").and_then(Value::as_str)? {
                "ReviewRequestedEvent" => RequestEventKind::Requested,
                "ReviewRequestRemovedEvent" => RequestEventKind::Removed,
                _ => return None,
            };
            let id = n.get("id").and_then(Value::as_str)?.to_owned();
            let reviewer = parse_reviewer(n.get("requestedReviewer"));
            let created_at = n.get("createdAt").and_then(Value::as_str).map(str::to_owned);
            Some(ReviewRequestEvent { id, kind, reviewer, created_at })
        })
        .collect();
    (truncated, items)
}

fn parse_reviewer(v: Option<&Value>) -> Reviewer {
    let Some(obj) = v.and_then(Value::as_object) else {
        return Reviewer::Other;
    };
    match obj.get("__typename").and_then(Value::as_str) {
        Some("User") => obj
            .get("login")
            .and_then(Value::as_str)
            .map_or(Reviewer::Other, |l| Reviewer::User(sanitize_text(l, 64))),
        Some("Team") => Reviewer::Team {
            slug: obj.get("slug").and_then(Value::as_str).map(|s| sanitize_text(s, 64)),
            name: obj.get("name").and_then(Value::as_str).map(|s| sanitize_text(s, 64)),
        },
        _ => Reviewer::Other,
    }
}

/// Bounded FIFO deduplication set.
#[derive(Clone, Debug, Default)]
struct BoundedSet {
    set: HashSet<String>,
    order: std::collections::VecDeque<String>,
    cap: usize,
}

impl BoundedSet {
    fn new(cap: usize) -> Self {
        Self { set: HashSet::new(), order: std::collections::VecDeque::new(), cap }
    }

    /// Inserts `key`, returning `true` if it was not already present.
    fn insert(&mut self, key: String) -> bool {
        if !self.set.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        while self.order.len() > self.cap {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        true
    }

    fn contains(&self, key: &str) -> bool {
        self.set.contains(key)
    }

    #[allow(dead_code)]
    fn clear(&mut self) {
        self.set.clear();
        self.order.clear();
    }
}

/// In-memory PR event tracker with silent baseline and per-event deduplication.
#[derive(Clone, Debug)]
pub struct Tracker {
    baselined: bool,
    viewer: Option<String>,
    last_poll_epoch: Option<u64>,
    tracked_authored: BTreeSet<String>,
    active_requested: BTreeSet<String>,
    seen_checks: BoundedSet,
    seen_reviews: BoundedSet,
    seen_timeline: BoundedSet,
    seen_merged: BoundedSet,
    consecutive_failures: u32,
    last_rate_limit: Option<RateLimit>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    pub fn new() -> Self {
        Self {
            baselined: false,
            viewer: None,
            last_poll_epoch: None,
            tracked_authored: BTreeSet::new(),
            active_requested: BTreeSet::new(),
            seen_checks: BoundedSet::new(MAX_SEEN_IDS),
            seen_reviews: BoundedSet::new(MAX_SEEN_IDS),
            seen_timeline: BoundedSet::new(MAX_SEEN_IDS),
            seen_merged: BoundedSet::new(MAX_SEEN_IDS),
            consecutive_failures: 0,
            last_rate_limit: None,
        }
    }

    #[allow(dead_code)]
    pub fn is_baselined(&self) -> bool {
        self.baselined
    }

    pub fn last_poll_epoch(&self) -> Option<u64> {
        self.last_poll_epoch
    }

    #[allow(dead_code)]
    pub fn last_rate_limit(&self) -> Option<&RateLimit> {
        self.last_rate_limit.as_ref()
    }

    pub fn tracked_count(&self) -> usize {
        self.tracked_authored.len() + self.active_requested.len()
    }

    /// Resets all state so the next successful poll establishes a fresh silent baseline.
    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.baselined = false;
        self.viewer = None;
        self.last_poll_epoch = None;
        self.tracked_authored.clear();
        self.active_requested.clear();
        self.seen_checks.clear();
        self.seen_reviews.clear();
        self.seen_timeline.clear();
        self.seen_merged.clear();
        self.consecutive_failures = 0;
        self.last_rate_limit = None;
    }

    /// Returns tracked PR IDs that disappeared from the latest `MAIN_QUERY`
    /// open-PR lists and are not already confirmed in `snapshot.merged`.
    pub fn missing_pr_ids(&self, snapshot: &Snapshot) -> Vec<String> {
        if !self.baselined {
            return Vec::new();
        }
        let open_authored: HashSet<&str> = snapshot.authored.iter().map(|p| p.id.as_str()).collect();
        let open_requested: HashSet<&str> = snapshot.requested.iter().map(|p| p.id.as_str()).collect();
        let merged_ids: HashSet<&str> = snapshot.merged.iter().map(|p| p.id.as_str()).collect();

        let mut missing = Vec::new();
        if !snapshot.authored_missing {
            for id in self.tracked_authored.iter() {
                if !open_authored.contains(id.as_str()) && !merged_ids.contains(id.as_str()) {
                    missing.push(id.clone());
                }
            }
        }
        // When `requested` is missing (partial error) or truncated (`hasNextPage`),
        // a PR absent from page 1 may still be review-requested, so skip fallback
        // lookups that would otherwise emit false `ReviewRequestRemoved` alerts.
        if !snapshot.requested_missing && !snapshot.truncation.requested {
            for id in self.active_requested.iter() {
                if !open_requested.contains(id.as_str()) && !missing.contains(id) {
                    missing.push(id.clone());
                }
            }
        }
        missing.truncate(MAX_FALLBACK_IDS);
        missing
    }

    /// Ingests a snapshot, updates deduplication state, and returns newly
    /// observed alerts filtered by `categories`.
    ///
    /// Category filtering runs *after* deduplication so enabling a category
    /// later never replays historical events.
    pub fn apply(
        &mut self,
        snapshot: &Snapshot,
        categories: Categories,
        now_epoch: u64,
    ) -> Vec<PrAlert> {
        let silent = !self.baselined;
        if let Some(login) = &snapshot.viewer {
            self.viewer = Some(login.clone());
        }
        if let Some(rl) = &snapshot.rate_limit {
            self.last_rate_limit = Some(rl.clone());
        }
        self.consecutive_failures = 0;
        // What is older than the last check is not news. Only the first 15 pull
        // requests are read, so an old one can come back with all it has.
        let since = self.last_poll_epoch.map_or(0, |last| last.saturating_sub(MERGED_OVERLAP_SECS));
        self.last_poll_epoch = Some(now_epoch);

        let viewer = self.viewer.clone();
        let mut raw_alerts = Vec::new();

        // 1. Authored PRs: individual check runs/contexts and submitted reviews.
        let mut next_authored = if snapshot.authored_missing {
            self.tracked_authored.clone()
        } else {
            BTreeSet::new()
        };
        if !snapshot.authored_missing {
            for pr in &snapshot.authored {
                next_authored.insert(pr.id.clone());
                self.diff_checks(pr, since, silent, &mut raw_alerts);
                self.diff_reviews(pr, viewer.as_deref(), since, silent, &mut raw_alerts);
            }
        }

        // 2. Merged PRs from the time-windowed search + resolved fallback lookup.
        let resolved_by_id: HashMap<&str, &PullRequest> = snapshot
            .resolved_missing
            .iter()
            .map(|p| (p.id.as_str(), p))
            .collect();

        if !snapshot.merged_missing {
            for pr in &snapshot.merged {
                if pr.merged && self.seen_merged.insert(pr.id.clone()) && !silent {
                    raw_alerts.push(PrAlert {
                        dedupe_key: format!("merged:{}", pr.id),
                        pr_id: pr.id.clone(),
                        repo: pr.repo.clone(),
                        number: pr.number,
                        title: pr.title.clone(),
                        url: pr.url.clone(),
                        kind: AlertKind::Merged,
                    });
                }
            }
        }
        if !snapshot.authored_missing {
            let mut retained = 0usize;
            for old_id in &self.tracked_authored {
                if next_authored.contains(old_id) {
                    continue;
                }
                if let Some(resolved) = resolved_by_id.get(old_id.as_str()) {
                    if resolved.merged && self.seen_merged.insert(resolved.id.clone()) && !silent {
                        raw_alerts.push(PrAlert {
                            dedupe_key: format!("merged:{}", resolved.id),
                            pr_id: resolved.id.clone(),
                            repo: resolved.repo.clone(),
                            number: resolved.number,
                            title: resolved.title.clone(),
                            url: resolved.url.clone(),
                            kind: AlertKind::Merged,
                        });
                    } else if snapshot.truncation.authored
                        && resolved.state == PrState::Open
                        && retained < MAX_FALLBACK_IDS
                    {
                        next_authored.insert(old_id.clone());
                        retained += 1;
                    }
                } else if (snapshot.fallback_failed || snapshot.truncation.authored)
                    && !self.seen_merged.contains(old_id)
                    && retained < MAX_FALLBACK_IDS
                {
                    // Fallback lookup failed transiently or authored search was truncated;
                    // retain tracking so a later poll can still observe the merge.
                    next_authored.insert(old_id.clone());
                    retained += 1;
                }
            }
        }
        self.tracked_authored = next_authored;

        // 3. Review-requested PRs: membership changes + timeline add/remove events.
        let mut next_requested = if snapshot.requested_missing {
            self.active_requested.clone()
        } else {
            BTreeSet::new()
        };
        let mut requested_via_timeline: HashSet<String> = HashSet::new();

        if !snapshot.requested_missing {
            for pr in &snapshot.requested {
                let was_active = self.active_requested.contains(&pr.id);
                next_requested.insert(pr.id.clone());

                for ev in &pr.request_events {
                    if !self.seen_timeline.insert(ev.id.clone()) || silent || !is_new(ev.created_at.as_deref(), since) {
                        continue;
                    }
                    let targets_viewer = viewer
                        .as_deref()
                        .is_some_and(|login| ev.reviewer.matches_user(login));
                    if !targets_viewer {
                        continue;
                    }
                    match ev.kind {
                        RequestEventKind::Requested => {
                            requested_via_timeline.insert(pr.id.clone());
                            raw_alerts.push(PrAlert {
                                dedupe_key: format!("review_req_ev:{}", ev.id),
                                pr_id: pr.id.clone(),
                                repo: pr.repo.clone(),
                                number: pr.number,
                                title: pr.title.clone(),
                                url: pr.url.clone(),
                                kind: AlertKind::ReviewRequested,
                            });
                        }
                        RequestEventKind::Removed => {
                            raw_alerts.push(PrAlert {
                                dedupe_key: format!("review_unreq_ev:{}", ev.id),
                                pr_id: pr.id.clone(),
                                repo: pr.repo.clone(),
                                number: pr.number,
                                title: pr.title.clone(),
                                url: pr.url.clone(),
                                kind: AlertKind::ReviewRequestRemoved,
                            });
                        }
                    }
                }

                // Catch requests routed via teams (where timeline reviewer is Team,
                // not User(viewer.login)) or when timelineItems truncated the event.
                let asked = pr.request_events.iter().rfind(|e| e.kind == RequestEventKind::Requested);
                let is_old = asked.is_some_and(|e| !is_new(e.created_at.as_deref(), since));
                if !was_active && !silent && !is_old && !requested_via_timeline.contains(&pr.id) {
                    raw_alerts.push(PrAlert {
                        dedupe_key: format!("review_req_enter:{}:{}", pr.id, pr.updated_at.as_deref().unwrap_or("")),
                        pr_id: pr.id.clone(),
                        repo: pr.repo.clone(),
                        number: pr.number,
                        title: pr.title.clone(),
                        url: pr.url.clone(),
                        kind: AlertKind::ReviewRequested,
                    });
                }
            }

            // PRs that left `review-requested:@me`: check fallback node lookup to
            // distinguish an actual removal on an open PR from merge/close.
            // If `requested` was truncated, retain off-page PRs instead of
            // emitting false removals or oscillating when they rotate back in.
            let mut retained = 0usize;
            for old_id in &self.active_requested {
                if next_requested.contains(old_id) || silent {
                    continue;
                }
                if snapshot.truncation.requested {
                    if retained < MAX_FALLBACK_IDS {
                        next_requested.insert(old_id.clone());
                        retained += 1;
                    }
                    continue;
                }
                let Some(resolved) = resolved_by_id.get(old_id.as_str()) else {
                    if snapshot.fallback_failed && retained < MAX_FALLBACK_IDS {
                        next_requested.insert(old_id.clone());
                        retained += 1;
                    }
                    continue;
                };
                // GitHub also takes the user off the list once they review, so
                // only an event of its own says that the request was removed.
                for ev in &resolved.request_events {
                    if !self.seen_timeline.insert(ev.id.clone()) {
                        continue;
                    }
                    let targets_viewer = viewer
                        .as_deref()
                        .is_some_and(|login| ev.reviewer.matches_user(login));
                    if targets_viewer && ev.kind == RequestEventKind::Removed {
                        raw_alerts.push(PrAlert {
                            dedupe_key: format!("review_unreq_ev:{}", ev.id),
                            pr_id: resolved.id.clone(),
                            repo: resolved.repo.clone(),
                            number: resolved.number,
                            title: resolved.title.clone(),
                            url: resolved.url.clone(),
                            kind: AlertKind::ReviewRequestRemoved,
                        });
                    }
                }
            }
        }
        self.active_requested = next_requested;
        if !snapshot.authored_missing && !snapshot.requested_missing && !snapshot.merged_missing {
            self.baselined = true;
        }

        raw_alerts
            .into_iter()
            .filter(|a| a.kind.category_enabled(categories))
            .collect()
    }

    fn diff_checks(&mut self, pr: &PullRequest, since: u64, silent: bool, out: &mut Vec<PrAlert>) {
        let sha = pr.head_oid.as_deref().unwrap_or("");
        if !pr.checks.is_empty() {
            let mut saw_visible_failure = false;
            for check in &pr.checks {
                if check.outcome.is_pending() {
                    continue;
                }
                if check.outcome.is_failure() {
                    saw_visible_failure = true;
                }
                let key = format!("check:{}:{}:{}:{}", pr.id, sha, check.id, check.outcome.tag());
                if !self.seen_checks.insert(key.clone()) || silent || !is_new(check.timestamp.as_deref(), since) {
                    continue;
                }
                let kind = if check.outcome.is_success() {
                    AlertKind::CheckPassed { name: check.name.clone(), outcome: check.outcome.clone() }
                } else if check.outcome.is_failure() {
                    AlertKind::CheckFailed { name: check.name.clone(), outcome: check.outcome.clone() }
                } else {
                    continue;
                };
                out.push(PrAlert {
                    dedupe_key: key,
                    pr_id: pr.id.clone(),
                    repo: pr.repo.clone(),
                    number: pr.number,
                    title: pr.title.clone(),
                    url: check.url.clone().unwrap_or_else(|| pr.url.clone()),
                    kind,
                });
            }
            // If contexts were truncated past CONTEXTS_LIMIT and the aggregate rollup
            // reports a failure not visible in the returned contexts, surface it.
            if pr.checks_truncated && !saw_visible_failure {
                if let Some(outcome) = &pr.rollup_state {
                    if outcome.is_failure() {
                        let key = format!("check:{}:{}:__rollup_truncated__:{}", pr.id, sha, outcome.tag());
                        if self.seen_checks.insert(key.clone()) && !silent {
                            out.push(PrAlert {
                                dedupe_key: key,
                                pr_id: pr.id.clone(),
                                repo: pr.repo.clone(),
                                number: pr.number,
                                title: pr.title.clone(),
                                url: pr.url.clone(),
                                kind: AlertKind::CheckFailed {
                                    name: "Checks".into(),
                                    outcome: outcome.clone(),
                                },
                            });
                        }
                    }
                }
            }
        } else if let Some(outcome) = &pr.rollup_state {
            if outcome.is_pending() {
                return;
            }
            let key = format!("check:{}:{}:__rollup__:{}", pr.id, sha, outcome.tag());
            if !self.seen_checks.insert(key.clone()) || silent {
                return;
            }
            let kind = if outcome.is_success() {
                AlertKind::CheckPassed { name: "Checks".into(), outcome: outcome.clone() }
            } else if outcome.is_failure() {
                AlertKind::CheckFailed { name: "Checks".into(), outcome: outcome.clone() }
            } else {
                return;
            };
            out.push(PrAlert {
                dedupe_key: key,
                pr_id: pr.id.clone(),
                repo: pr.repo.clone(),
                number: pr.number,
                title: pr.title.clone(),
                url: pr.url.clone(),
                kind,
            });
        }
    }

    fn diff_reviews(
        &mut self,
        pr: &PullRequest,
        viewer: Option<&str>,
        since: u64,
        silent: bool,
        out: &mut Vec<PrAlert>,
    ) {
        for review in &pr.reviews {
            if review.state == ReviewState::Pending {
                continue;
            }
            let key = format!("review:{}", review.id);
            if !self.seen_reviews.insert(key.clone()) || silent || !is_new(review.submitted_at.as_deref(), since) {
                continue;
            }
            if let (Some(me), Some(author)) = (viewer, review.author.as_deref()) {
                if author.eq_ignore_ascii_case(me) {
                    continue;
                }
            }
            out.push(PrAlert {
                dedupe_key: key,
                pr_id: pr.id.clone(),
                repo: pr.repo.clone(),
                number: pr.number,
                title: pr.title.clone(),
                url: review.url.clone().unwrap_or_else(|| pr.url.clone()),
                kind: AlertKind::ReviewSubmitted {
                    reviewer: review.author.clone(),
                    state: review.state.clone(),
                },
            });
        }
    }

    /// Computes the next polling delay after a successful poll.
    pub fn next_interval_after_ok(&self, snapshot: &Snapshot, now_epoch: u64) -> Duration {
        let has_pending = snapshot.authored.iter().any(PullRequest::has_pending_checks);
        let has_active = !snapshot.authored.is_empty()
            || !snapshot.requested.is_empty()
            || (snapshot.authored_missing && !self.tracked_authored.is_empty())
            || (snapshot.requested_missing && !self.active_requested.is_empty());
        let base = if has_pending {
            INTERVAL_PENDING
        } else if has_active {
            INTERVAL_ACTIVE
        } else {
            INTERVAL_IDLE
        };
        if let Some(rl) = snapshot.rate_limit.as_ref().or(self.last_rate_limit.as_ref()) {
            if rl.remaining < RATE_LIMIT_PAUSE {
                return reset_wait(rl.reset_at, now_epoch);
            }
            if rl.remaining < RATE_LIMIT_SLOW {
                return (base * 2).max(INTERVAL_MIN_SLOW);
            }
        }
        base
    }

    /// Computes the next polling decision after an error.
    pub fn next_action_after_err(&mut self, err: &GhError, now_epoch: u64) -> PollAction {
        match err {
            GhError::MissingCli | GhError::NotAuthenticated(_) => {
                self.consecutive_failures = self.consecutive_failures.saturating_add(1);
                PollAction::Stop
            }
            GhError::RateLimited { reset_at, .. } => {
                self.consecutive_failures = self.consecutive_failures.saturating_add(1);
                let wait = if reset_at.is_some() {
                    reset_wait(*reset_at, now_epoch)
                } else {
                    exponential_backoff(self.consecutive_failures).max(INTERVAL_RATE_LIMIT_FLOOR)
                };
                PollAction::RetryAfter(wait)
            }
            GhError::Timeout(_) | GhError::CommandFailed(_) | GhError::BadResponse(_) => {
                self.consecutive_failures = self.consecutive_failures.saturating_add(1);
                PollAction::RetryAfter(exponential_backoff(self.consecutive_failures))
            }
        }
    }
}

/// Whether something is from after `since`. Without a readable time it counts as new.
fn is_new(at: Option<&str>, since: u64) -> bool {
    at.and_then(parse_iso8601).is_none_or(|at| at >= since)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollAction {
    RetryAfter(Duration),
    Stop,
}

pub fn exponential_backoff(failures: u32) -> Duration {
    let shift = failures.saturating_sub(1).min(4);
    let secs = INTERVAL_PENDING.as_secs().saturating_mul(1u64 << shift);
    Duration::from_secs(secs).min(INTERVAL_MAX_BACKOFF)
}

fn reset_wait(reset_at: Option<u64>, now_epoch: u64) -> Duration {
    match reset_at {
        Some(ts) => {
            let secs = ts.saturating_sub(now_epoch).saturating_add(10);
            Duration::from_secs(secs.clamp(60, 65 * 60))
        }
        None => INTERVAL_MAX_BACKOFF,
    }
}

/// Abstract runner for executing `gh` invocations so unit tests can mock all
/// responses and error conditions without spawning `gh` or using credentials.
pub trait GhRunner {
    fn run_graphql(&self, request_body: &str) -> Result<String, GhError>;
}

/// Executes a full poll using `runner`: runs `MAIN_QUERY`, and if any tracked
/// PRs disappeared from open-PR searches, runs one batched `NODES_QUERY`.
#[allow(dead_code)]
pub fn fetch_snapshot(
    runner: &dyn GhRunner,
    tracker: &Tracker,
    now_epoch: u64,
) -> Result<Snapshot, GhError> {
    match fetch_snapshot_cancellable(runner, tracker, now_epoch, None)? {
        Some(snapshot) => Ok(snapshot),
        None => Err(GhError::CommandFailed("cancelled".into())),
    }
}

/// Like [`fetch_snapshot`], but checks `stop` after `MAIN_QUERY` so a cancelled
/// worker exits immediately without launching the fallback `NODES_QUERY`.
pub fn fetch_snapshot_cancellable(
    runner: &dyn GhRunner,
    tracker: &Tracker,
    now_epoch: u64,
    stop: Option<&AtomicBool>,
) -> Result<Option<Snapshot>, GhError> {
    let main_req = build_main_request(tracker.last_poll_epoch(), now_epoch).to_string();
    let main_raw = runner.run_graphql(&main_req)?;
    if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
        return Ok(None);
    }
    let mut snapshot = parse_main_response(&main_raw)?;

    let missing = tracker.missing_pr_ids(&snapshot);
    if !missing.is_empty() {
        if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Ok(None);
        }
        let nodes_req = build_nodes_request(&missing).to_string();
        match runner.run_graphql(&nodes_req) {
            Ok(nodes_raw) => match parse_nodes_response(&nodes_raw) {
                Ok((resolved, rl)) => {
                    snapshot.resolved_missing = resolved;
                    if let Some(mut next_rl) = rl {
                        if let Some(prev_rl) = &snapshot.rate_limit {
                            next_rl.cost = prev_rl.cost.saturating_add(next_rl.cost);
                            next_rl.node_count = prev_rl.node_count.saturating_add(next_rl.node_count);
                        }
                        snapshot.rate_limit = Some(next_rl);
                    }
                }
                Err(err @ (GhError::RateLimited { .. } | GhError::NotAuthenticated(_))) => {
                    return Err(err);
                }
                Err(_) => {
                    snapshot.fallback_failed = true;
                }
            },
            Err(err @ (GhError::RateLimited { .. } | GhError::NotAuthenticated(_))) => {
                return Err(err);
            }
            Err(_) => {
                snapshot.fallback_failed = true;
            }
        }
    }
    Ok(Some(snapshot))
}

/// RAII guard that always clears an `AtomicBool` busy flag on drop.
#[allow(dead_code)]
pub struct BusyGuard<'a>(&'a AtomicBool);

#[allow(dead_code)]
impl<'a> BusyGuard<'a> {
    pub fn try_acquire(flag: &'a AtomicBool) -> Option<Self> {
        if flag.swap(true, Ordering::AcqRel) {
            None
        } else {
            Some(Self(flag))
        }
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// User-facing status of the GitHub background polling worker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GhStatus {
    #[default]
    Idle,
    Checking,
    Ok { last_poll_epoch: u64, tracked: usize, truncation: Truncation },
    MissingCli,
    NotAuthenticated(String),
    RateLimited { message: String, reset_at: Option<u64> },
    Error(String),
}

/// Messages posted from the background worker to the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Status(GhStatus),
    Alerts(Vec<PrAlert>),
}

enum WorkerCmd {
    SetCategories(Categories),
    CheckNow,
    Stop,
}

/// Shared gate preventing overlapping `gh` polls when the user toggles the
/// feature off and immediately back on while an earlier subprocess is exiting.
#[derive(Default)]
pub struct WorkerGate {
    busy: Mutex<bool>,
    changed: Condvar,
}

impl WorkerGate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn acquire(&self, stop: &AtomicBool) -> Option<GateGuard<'_>> {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        while *busy {
            if stop.load(Ordering::Acquire) {
                return None;
            }
            busy = self.changed.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        *busy = true;
        Some(GateGuard(self))
    }

    #[cfg(test)]
    pub fn is_busy(&self) -> bool {
        *self.busy.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct GateGuard<'a>(&'a WorkerGate);

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        let mut busy = self.0.busy.lock().unwrap_or_else(|e| e.into_inner());
        *busy = false;
        self.0.changed.notify_all();
    }
}

/// Owned handle to the background GitHub polling worker. Dropping it stops the
/// worker promptly without blocking the UI thread on an in-flight `gh` call.
pub struct Worker {
    stop: Arc<AtomicBool>,
    gate: Arc<WorkerGate>,
    tx: mpsc::Sender<WorkerCmd>,
}

impl Worker {
    /// Starts polling using the user's existing `gh` CLI authentication.
    pub fn start(
        categories: Categories,
        generation: u64,
        gate: Arc<WorkerGate>,
    ) -> Self {
        Self::start_with_runner(
            categories,
            generation,
            gate,
            CliRunner::default(),
            move |news| {
                super::post(super::Event::GitHub { generation, news });
            },
        )
    }

    /// Starts a worker with a custom `GhRunner` and callback for unit tests.
    pub fn start_with_runner<R, F>(
        categories: Categories,
        _generation: u64,
        gate: Arc<WorkerGate>,
        runner: R,
        mut emit: F,
    ) -> Self
    where
        R: GhRunner + Send + 'static,
        F: FnMut(News) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let gate_bg = Arc::clone(&gate);
        thread::spawn(move || {
            run_worker(categories, stop_bg, gate_bg, rx, runner, &mut emit);
        });
        Self { stop, gate, tx }
    }

    /// Updates category filtering without restarting the worker or resetting its baseline.
    pub fn set_categories(&self, categories: Categories) {
        let _ = self.tx.send(WorkerCmd::SetCategories(categories));
    }

    /// Requests an immediate poll (also retries after `MissingCli`/`NotAuthenticated`).
    pub fn check_now(&self) {
        let _ = self.tx.send(WorkerCmd::CheckNow);
    }

    /// Signals the worker to exit without blocking the caller.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        {
            let _lock = self.gate.busy.lock().unwrap_or_else(|e| e.into_inner());
            self.gate.changed.notify_all();
        }
        let _ = self.tx.send(WorkerCmd::Stop);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn drain_pending(rx: &mpsc::Receiver<WorkerCmd>, categories: &mut Categories) -> bool {
    loop {
        match rx.try_recv() {
            Ok(WorkerCmd::SetCategories(next)) => *categories = next,
            Ok(WorkerCmd::CheckNow) => {}
            Ok(WorkerCmd::Stop) | Err(mpsc::TryRecvError::Disconnected) => return false,
            Err(mpsc::TryRecvError::Empty) => return true,
        }
    }
}

fn run_worker<R: GhRunner, F: FnMut(News)>(
    mut categories: Categories,
    stop: Arc<AtomicBool>,
    gate: Arc<WorkerGate>,
    rx: mpsc::Receiver<WorkerCmd>,
    runner: R,
    emit: &mut F,
) {
    let mut tracker = Tracker::new();
    let mut run_now = true;
    let mut next_poll_at: Option<Instant> = None;

    loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
        if !run_now {
            let cmd = match next_poll_at {
                Some(deadline) => {
                    let wait = deadline.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        run_now = true;
                        continue;
                    }
                    match rx.recv_timeout(wait) {
                        Ok(cmd) => Some(cmd),
                        Err(RecvTimeoutError::Timeout) => {
                            run_now = true;
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                None => match rx.recv() {
                    Ok(cmd) => Some(cmd),
                    Err(_) => return,
                },
            };
            match cmd {
                Some(WorkerCmd::SetCategories(next)) => {
                    categories = next;
                    continue;
                }
                Some(WorkerCmd::CheckNow) => {}
                Some(WorkerCmd::Stop) | None => return,
            }
        }
        run_now = false;
        if !drain_pending(&rx, &mut categories) || stop.load(Ordering::Acquire) {
            return;
        }

        let Some(_guard) = gate.acquire(&stop) else {
            return;
        };
        if !drain_pending(&rx, &mut categories) || stop.load(Ordering::Acquire) {
            return;
        }
        emit(News::Status(GhStatus::Checking));
        let now = now_epoch();
        let result = fetch_snapshot_cancellable(&runner, &tracker, now, Some(&stop));
        // Never emit stale status or alerts after the user switched GitHub off.
        if stop.load(Ordering::Acquire) {
            return;
        }
        // Coalesce any CheckNow clicks that arrived while this poll was running.
        if !drain_pending(&rx, &mut categories) || stop.load(Ordering::Acquire) {
            return;
        }
        match result {
            Ok(Some(snapshot)) => {
                let alerts = tracker.apply(&snapshot, categories, now);
                let status = GhStatus::Ok {
                    last_poll_epoch: now,
                    tracked: tracker.tracked_count(),
                    truncation: snapshot.truncation,
                };
                emit(News::Status(status));
                if !alerts.is_empty() {
                    emit(News::Alerts(alerts));
                }
                next_poll_at = Some(Instant::now() + tracker.next_interval_after_ok(&snapshot, now));
            }
            Ok(None) => return,
            Err(err) => {
                let status = match &err {
                    GhError::MissingCli => GhStatus::MissingCli,
                    GhError::NotAuthenticated(msg) => GhStatus::NotAuthenticated(msg.clone()),
                    GhError::RateLimited { message, reset_at } => GhStatus::RateLimited {
                        message: message.clone(),
                        reset_at: *reset_at,
                    },
                    other => GhStatus::Error(other.user_message()),
                };
                emit(News::Status(status));
                next_poll_at = match tracker.next_action_after_err(&err, now) {
                    PollAction::RetryAfter(wait) => Some(Instant::now() + wait),
                    PollAction::Stop => None,
                };
            }
        }
    }
}

/// Returns true only when an incoming worker event still matches the active
/// worker generation and the master switch is enabled.
pub fn accept_event(active_gen: u64, enabled: bool, event_gen: u64) -> bool {
    enabled && event_gen == active_gen
}

/// Opens a validated `https://` GitHub notification link (pull request, review,
/// or check run) in the user's browser.
pub fn open_pr_url(raw: &str) -> bool {
    match safe_url(raw) {
        Some(url) => {
            crate::launch::web(&url);
            true
        }
        None => false,
    }
}

/// Real `gh` CLI runner reusing existing `gh` authentication.
pub struct CliRunner {
    pub program: String,
    pub timeout: Duration,
}

impl Default for CliRunner {
    fn default() -> Self {
        Self {
            program: String::new(),
            timeout: DEFAULT_TIMEOUT,
        }
    }
}

impl GhRunner for CliRunner {
    fn run_graphql(&self, request_body: &str) -> Result<String, GhError> {
        // Re-resolve when empty so installing `gh` while Skylight is open works
        // on the next Check now without restarting the worker.
        let program = if self.program.is_empty() {
            find_gh_program()
        } else {
            self.program.clone()
        };
        run_command_with_timeout(
            &program,
            &["api", "graphql", "--input", "-"],
            request_body.as_bytes(),
            self.timeout,
        )
    }
}

fn find_gh_program() -> String {
    #[cfg(target_os = "macos")]
    {
        for candidate in ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"] {
            if Path::new(candidate).is_file() {
                return candidate.to_owned();
            }
        }
    }
    #[cfg(windows)]
    {
        // Prefer PATH first so custom installs (Scoop, Winget, etc.) win.
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                if dir.join("gh.exe").is_file() || dir.join("gh.cmd").is_file() {
                    return "gh".to_owned();
                }
            }
        }
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(base) = std::env::var_os(var) {
                let candidate = std::path::PathBuf::from(base).join("GitHub CLI").join("gh.exe");
                if candidate.is_file() {
                    return candidate.to_string_lossy().into_owned();
                }
            }
        }
    }
    "gh".to_owned()
}

/// Runs an external program with bounded stdin/stdout/stderr handling and an
/// enforced timeout that kills and reaps hung child processes.
pub fn run_command_with_timeout(
    program: &str,
    args: &[&str],
    stdin_bytes: &[u8],
    timeout: Duration,
) -> Result<String, GhError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    quiet_command(&mut cmd);

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            GhError::MissingCli
        } else {
            GhError::CommandFailed(e.to_string())
        }
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        let payload = stdin_bytes.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&payload);
            let _ = stdin.flush();
            // Dropped immediately so the child sees EOF.
        });
    }

    let (out_tx, out_rx) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        thread::spawn(move || {
            let _ = out_tx.send(read_bounded(stdout, MAX_OUTPUT_BYTES));
        });
    }
    let (err_tx, err_rx) = mpsc::channel();
    if let Some(stderr) = child.stderr.take() {
        thread::spawn(move || {
            let _ = err_tx.send(read_bounded(stderr, MAX_OUTPUT_BYTES));
        });
    }

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(GhError::Timeout(timeout));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GhError::CommandFailed(e.to_string()));
            }
        }
    };

    let (stdout, stdout_truncated) = match out_rx.recv_timeout(Duration::from_millis(500)) {
        Ok(res) => res,
        Err(_) => {
            if status.success() {
                return Err(GhError::BadResponse("stdout did not close after process exited".into()));
            }
            (Vec::new(), false)
        }
    };
    let (stderr, _) = err_rx
        .recv_timeout(Duration::from_millis(500))
        .unwrap_or_else(|_| (Vec::new(), false));

    if !status.success() {
        // `gh` also fails when only a part of the reply has an error.
        if !stdout_truncated && has_data(&stdout) {
            return String::from_utf8(stdout)
                .map_err(|e| GhError::BadResponse(format!("non-UTF-8 output: {e}")));
        }
        let err_text = String::from_utf8_lossy(&stderr).trim().to_owned();
        let out_text = String::from_utf8_lossy(&stdout).trim().to_owned();
        let detail = if !err_text.is_empty() { err_text } else { out_text };
        if is_auth_message(&detail) {
            return Err(GhError::NotAuthenticated(detail));
        }
        if is_rate_limit_message(&detail) {
            return Err(GhError::RateLimited { message: detail, reset_at: None });
        }
        if stdout_truncated {
            return Err(GhError::BadResponse(format!(
                "output exceeded {MAX_OUTPUT_BYTES} byte limit"
            )));
        }
        return Err(GhError::CommandFailed(if detail.is_empty() {
            format!("exit status {status}")
        } else {
            detail
        }));
    }

    if stdout_truncated {
        return Err(GhError::BadResponse(format!(
            "output exceeded {MAX_OUTPUT_BYTES} byte limit"
        )));
    }

    String::from_utf8(stdout)
        .map_err(|e| GhError::BadResponse(format!("non-UTF-8 output: {e}")))
}

/// Whether a reply holds data, even if it also tells of errors.
fn has_data(reply: &[u8]) -> bool {
    serde_json::from_slice::<Value>(reply).is_ok_and(|v| v.get("data").is_some_and(Value::is_object))
}

fn read_bounded(mut reader: impl Read, limit: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    while buf.len() < limit {
        let want = chunk.len().min(limit - buf.len());
        match reader.read(&mut chunk[..want]) {
            Ok(0) => return (buf, false),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return (buf, false),
        }
    }
    let mut extra = [0u8; 1];
    let truncated = matches!(reader.read(&mut extra), Ok(1));
    (buf, truncated)
}

#[cfg(windows)]
fn quiet_command(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn quiet_command(_: &mut Command) {}

fn is_auth_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("not logged into")
        || lower.contains("gh auth login")
        || lower.contains("bad credentials")
        || lower.contains("requires authentication")
        || lower.contains("http 401")
}

fn is_rate_limit_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("rate limit")
        || lower.contains("secondary rate")
        || lower.contains("http 429")
        || lower.contains("abuse detection")
}

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Formats UTC epoch seconds as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn format_iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let h = sod / 3600;
    let min = (sod % 3600) / 60;
    let s = sod % 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
}

/// Parses an ISO-8601 UTC timestamp `YYYY-MM-DDTHH:MM:SSZ` into epoch seconds.
pub fn parse_iso8601(s: &str) -> Option<u64> {
    let s = s.trim().strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut dparts = date.split('-');
    let y: i64 = dparts.next()?.parse().ok()?;
    let m: u32 = dparts.next()?.parse().ok()?;
    let d: u32 = dparts.next()?.parse().ok()?;
    if dparts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut tparts = time.split(':');
    let h: u64 = tparts.next()?.parse().ok()?;
    let min: u64 = tparts.next()?.parse().ok()?;
    let sec_str = tparts.next()?;
    let sec: u64 = sec_str.split('.').next()?.parse().ok()?;
    if tparts.next().is_some() || h > 23 || min > 59 || sec > 60 {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if days < 0 {
        return None;
    }
    Some(days as u64 * 86_400 + h * 3600 + min * 60 + sec)
}

// Howard Hinnant's Gregorian calendar conversion algorithms.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (y + i64::from(m <= 2), m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockRunner {
        responses: RefCell<std::collections::VecDeque<Result<String, GhError>>>,
        requests: RefCell<Vec<String>>,
    }

    impl MockRunner {
        fn new(responses: Vec<Result<String, GhError>>) -> Self {
            Self {
                responses: RefCell::new(responses.into()),
                requests: RefCell::new(Vec::new()),
            }
        }
    }

    impl GhRunner for MockRunner {
        fn run_graphql(&self, request_body: &str) -> Result<String, GhError> {
            self.requests.borrow_mut().push(request_body.to_owned());
            self.responses
                .borrow_mut()
                .pop_front()
                .expect("unexpected extra gh call")
        }
    }

    fn main_fixture(authored: Value, requested: Value, merged: Value, remaining: u32) -> String {
        json!({
            "data": {
                "rateLimit": {
                    "cost": 9,
                    "remaining": remaining,
                    "limit": 5000,
                    "used": 5000 - remaining,
                    "nodeCount": 850,
                    "resetAt": "2026-12-25T15:30:00Z"
                },
                "viewer": { "login": "octocat" },
                "authored": { "nodes": authored },
                "requested": { "nodes": requested },
                "merged": { "nodes": merged }
            }
        })
        .to_string()
    }

    fn check_run(id: &str, name: &str, status: &str, conclusion: Option<&str>, url: &str) -> Value {
        json!({
            "__typename": "CheckRun",
            "id": id,
            "name": name,
            "status": status,
            "conclusion": conclusion,
            "detailsUrl": url,
            "completedAt": "2026-12-25T14:00:00Z"
        })
    }

    fn status_ctx(id: &str, context: &str, state: &str, url: &str) -> Value {
        json!({
            "__typename": "StatusContext",
            "id": id,
            "context": context,
            "state": state,
            "targetUrl": url,
            "createdAt": "2026-12-25T14:00:00Z"
        })
    }

    fn pr_node(id: &str, number: u64, sha: &str, checks: Value, reviews: Value) -> Value {
        json!({
            "id": id,
            "number": number,
            "title": format!("PR #{number}"),
            "url": format!("https://github.com/org/repo/pull/{number}"),
            "state": "OPEN",
            "merged": false,
            "mergedAt": null,
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "headRefOid": sha,
            "commits": {
                "nodes": [{
                    "commit": {
                        "statusCheckRollup": {
                            "state": "PENDING",
                            "contexts": {
                                "pageInfo": { "hasNextPage": false },
                                "nodes": checks
                            }
                        }
                    }
                }]
            },
            "reviews": { "nodes": reviews }
        })
    }

    #[test]
    fn baseline_is_silent_and_repeated_snapshot_dedupes() {
        let pr = pr_node(
            "PR_1",
            10,
            "sha1",
            json!([
                check_run("CR_1", "build", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1"),
                status_ctx("SC_1", "ci/lint", "FAILURE", "https://ci.example/1")
            ]),
            json!([
                {
                    "id": "REV_1",
                    "state": "APPROVED",
                    "submittedAt": "2026-12-25T13:59:00Z",
                    "url": "https://github.com/org/repo/pull/10#pullrequestreview-1",
                    "author": { "login": "alice" }
                }
            ]),
        );
        let req_pr = json!({
            "id": "PR_2",
            "number": 20,
            "title": "Need review",
            "url": "https://github.com/org/repo/pull/20",
            "updatedAt": "2026-12-25T13:50:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "author": { "login": "bob" },
            "timelineItems": {
                "nodes": [{
                    "__typename": "ReviewRequestedEvent",
                    "id": "TL_1",
                    "createdAt": "2026-12-25T13:50:00Z",
                    "requestedReviewer": { "__typename": "User", "login": "octocat" }
                }]
            }
        });
        let merged_pr = json!({
            "id": "PR_3",
            "number": 30,
            "title": "Old merge",
            "url": "https://github.com/org/repo/pull/30",
            "state": "MERGED",
            "merged": true,
            "mergedAt": "2026-12-25T13:40:00Z",
            "repository": { "nameWithOwner": "org/repo" }
        });
        let raw = main_fixture(json!([pr]), json!([req_pr]), json!([merged_pr]), 4800);
        let snap = parse_main_response(&raw).unwrap();
        assert_eq!(snap.rate_limit.as_ref().unwrap().cost, 9);

        let mut tracker = Tracker::new();
        assert!(tracker.apply(&snap, Categories::default(), 1_798_200_000).is_empty());
        assert!(tracker.is_baselined());
        // Exact repeat emits zero alerts.
        assert!(tracker.apply(&snap, Categories::default(), 1_798_200_120).is_empty());
    }

    #[test]
    fn multiple_events_on_same_pr_between_polls_are_all_emitted() {
        let mut tracker = Tracker::new();
        let initial = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                10,
                "sha1",
                json!([
                    check_run("CR_1", "test", "IN_PROGRESS", None, "https://github.com/org/repo/runs/1"),
                    status_ctx("SC_1", "lint", "PENDING", "https://ci.example/1")
                ]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4900,
        ))
        .unwrap();
        assert!(tracker.apply(&initial, Categories::default(), 1_000).is_empty());

        // Next poll: CR_1 passes, SC_1 fails, and 2 reviews arrive (+1 self-review ignored).
        let updated = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                10,
                "sha1",
                json!([
                    check_run("CR_1", "test", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1"),
                    status_ctx("SC_1", "lint", "FAILURE", "https://ci.example/1")
                ]),
                json!([
                    {
                        "id": "REV_SELF",
                        "state": "COMMENTED",
                        "submittedAt": "2026-12-25T14:01:00Z",
                        "url": "https://github.com/org/repo/pull/10#r0",
                        "author": { "login": "OctoCat" }
                    },
                    {
                        "id": "REV_1",
                        "state": "COMMENTED",
                        "submittedAt": "2026-12-25T14:02:00Z",
                        "url": "https://github.com/org/repo/pull/10#r1",
                        "author": { "login": "alice" }
                    },
                    {
                        "id": "REV_2",
                        "state": "APPROVED",
                        "submittedAt": "2026-12-25T14:03:00Z",
                        "url": "https://github.com/org/repo/pull/10#r2",
                        "author": { "login": "bob" }
                    }
                ])
            )]),
            json!([]),
            json!([]),
            4891,
        ))
        .unwrap();

        let alerts = tracker.apply(&updated, Categories::default(), 1_120);
        assert_eq!(alerts.len(), 4);
        assert!(alerts.iter().any(|a| matches!(&a.kind, AlertKind::CheckPassed { name, .. } if name == "test")));
        assert!(alerts.iter().any(|a| matches!(&a.kind, AlertKind::CheckFailed { name, .. } if name == "lint")));
        assert!(alerts.iter().any(|a| matches!(&a.kind, AlertKind::ReviewSubmitted { reviewer: Some(r), state: ReviewState::Commented } if r == "alice")));
        assert!(alerts.iter().any(|a| matches!(&a.kind, AlertKind::ReviewSubmitted { reviewer: Some(r), state: ReviewState::Approved } if r == "bob")));
        // Repeat emits nothing.
        assert!(tracker.apply(&updated, Categories::default(), 1_240).is_empty());
    }

    #[test]
    fn merged_pr_discovered_via_nodes_fallback_when_absent_from_search() {
        let mut tracker = Tracker::new();
        let first = parse_main_response(&main_fixture(
            json!([pr_node("PR_1", 42, "sha1", json!([]), json!([]))]),
            json!([]),
            json!([]),
            4900,
        ))
        .unwrap();
        assert!(tracker.apply(&first, Categories::default(), 1_798_200_000).is_empty());

        let mock = MockRunner::new(vec![
            // PR_1 disappeared from both `authored` and `merged` searches.
            Ok(main_fixture(json!([]), json!([]), json!([]), 4890)),
            // Batched fallback `nodes(ids: ["PR_1"])` confirms it merged.
            Ok(json!({
                "data": {
                    "rateLimit": { "cost": 1, "remaining": 4889, "limit": 5000, "used": 111, "nodeCount": 1, "resetAt": "2026-12-25T15:30:00Z" },
                    "nodes": [
                        null,
                        {
                            "__typename": "PullRequest",
                            "id": "PR_1",
                            "number": 42,
                            "title": "PR #42",
                            "url": "https://github.com/org/repo/pull/42",
                            "state": "MERGED",
                            "merged": true,
                            "mergedAt": "2026-12-25T14:05:00Z",
                            "updatedAt": "2026-12-25T14:05:00Z",
                            "repository": { "nameWithOwner": "org/repo" },
                            "timelineItems": { "nodes": [] }
                        }
                    ]
                }
            })
            .to_string()),
        ]);

        let snap = fetch_snapshot(&mock, &tracker, 1_798_200_300).unwrap();
        assert_eq!(mock.requests.borrow().len(), 2);
        let alerts = tracker.apply(&snap, Categories::default(), 1_798_200_300);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].kind, AlertKind::Merged);
        assert_eq!(alerts[0].pr_id, "PR_1");
    }

    #[test]
    fn review_request_added_removed_and_readded_are_detected() {
        let mut tracker = Tracker::new();
        let base_req = json!({
            "id": "PR_R",
            "number": 7,
            "title": "Review me",
            "url": "https://github.com/org/repo/pull/7",
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "author": { "login": "bob" },
            "timelineItems": {
                "nodes": [{
                    "__typename": "ReviewRequestedEvent",
                    "id": "TL_1",
                    "createdAt": "2026-12-25T14:00:00Z",
                    "requestedReviewer": { "__typename": "User", "login": "octocat" }
                }]
            }
        });
        let s0 = parse_main_response(&main_fixture(json!([]), json!([base_req]), json!([]), 4900)).unwrap();
        assert!(tracker.apply(&s0, Categories::default(), 1_000).is_empty());

        // Removed and re-requested while staying in `requested` search.
        let re_req = json!({
            "id": "PR_R",
            "number": 7,
            "title": "Review me",
            "url": "https://github.com/org/repo/pull/7",
            "updatedAt": "2026-12-25T14:02:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "author": { "login": "bob" },
            "timelineItems": {
                "nodes": [
                    {
                        "__typename": "ReviewRequestedEvent",
                        "id": "TL_1",
                        "createdAt": "2026-12-25T14:00:00Z",
                        "requestedReviewer": { "__typename": "User", "login": "octocat" }
                    },
                    {
                        "__typename": "ReviewRequestRemovedEvent",
                        "id": "TL_2",
                        "createdAt": "2026-12-25T14:01:00Z",
                        "requestedReviewer": { "__typename": "User", "login": "octocat" }
                    },
                    {
                        "__typename": "ReviewRequestedEvent",
                        "id": "TL_3",
                        "createdAt": "2026-12-25T14:02:00Z",
                        "requestedReviewer": { "__typename": "User", "login": "octocat" }
                    }
                ]
            }
        });
        let s1 = parse_main_response(&main_fixture(json!([]), json!([re_req]), json!([]), 4891)).unwrap();
        let alerts = tracker.apply(&s1, Categories::default(), 1_120);
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].kind, AlertKind::ReviewRequestRemoved);
        assert_eq!(alerts[1].kind, AlertKind::ReviewRequested);

        // Leaves `requested` while still OPEN, with a removal of its own.
        let mock = MockRunner::new(vec![
            Ok(main_fixture(json!([]), json!([]), json!([]), 4880)),
            Ok(json!({
                "data": {
                    "rateLimit": { "cost": 1, "remaining": 4879, "limit": 5000, "used": 121, "nodeCount": 1, "resetAt": "2026-12-25T15:30:00Z" },
                    "nodes": [{
                        "__typename": "PullRequest",
                        "id": "PR_R",
                        "number": 7,
                        "title": "Review me",
                        "url": "https://github.com/org/repo/pull/7",
                        "state": "OPEN",
                        "merged": false,
                        "updatedAt": "2026-12-25T14:03:00Z",
                        "repository": { "nameWithOwner": "org/repo" },
                        "timelineItems": { "nodes": [{
                            "__typename": "ReviewRequestRemovedEvent",
                            "id": "TL_4",
                            "createdAt": "2026-12-25T14:03:00Z",
                            "requestedReviewer": { "__typename": "User", "login": "octocat" }
                        }] }
                    }]
                }
            })
            .to_string()),
        ]);
        let s2 = fetch_snapshot(&mock, &tracker, 1_240).unwrap();
        let alerts = tracker.apply(&s2, Categories::default(), 1_240);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].kind, AlertKind::ReviewRequestRemoved);
    }

    #[test]
    fn category_filtering_suppresses_without_replaying_later() {
        let mut tracker = Tracker::new();
        let s0 = parse_main_response(&main_fixture(json!([]), json!([]), json!([]), 4900)).unwrap();
        tracker.apply(&s0, Categories::default(), 1_000);

        let s1 = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                1,
                "sha1",
                json!([check_run("CR_1", "ci", "COMPLETED", Some("FAILURE"), "https://github.com/org/repo/runs/1")]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4891,
        ))
        .unwrap();

        let no_checks = Categories { checks: false, review_requests: true, reviews: true, merged: true };
        assert!(tracker.apply(&s1, no_checks, 1_120).is_empty());
        // Turning checks back on must NOT replay the already-seen failure.
        assert!(tracker.apply(&s1, Categories::default(), 1_240).is_empty());
    }

    #[test]
    fn polling_intervals_rate_limit_and_backoff_behave_conservatively() {
        let mut tracker = Tracker::new();
        let now = parse_iso8601("2026-12-25T15:00:00Z").unwrap();

        let pending = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                1,
                "sha1",
                json!([check_run("CR_1", "build", "IN_PROGRESS", None, "https://github.com/org/repo/runs/1")]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4500,
        ))
        .unwrap();
        assert_eq!(tracker.next_interval_after_ok(&pending, now), INTERVAL_PENDING);

        let active = parse_main_response(&main_fixture(
            json!([pr_node("PR_1", 1, "sha1", json!([]), json!([]))]),
            json!([]),
            json!([]),
            4500,
        ))
        .unwrap();
        // Node fixture sets rollup state PENDING; clear it for active-idle check.
        let mut active_clean = active;
        active_clean.authored[0].rollup_state = None;
        assert_eq!(tracker.next_interval_after_ok(&active_clean, now), INTERVAL_ACTIVE);

        let idle = parse_main_response(&main_fixture(json!([]), json!([]), json!([]), 4500)).unwrap();
        assert_eq!(tracker.next_interval_after_ok(&idle, now), INTERVAL_IDLE);

        let low = parse_main_response(&main_fixture(json!([]), json!([]), json!([]), 150)).unwrap();
        assert_eq!(tracker.next_interval_after_ok(&low, now), Duration::from_secs(30 * 60));

        let exhausted = parse_main_response(&main_fixture(json!([]), json!([]), json!([]), 20)).unwrap();
        assert_eq!(tracker.next_interval_after_ok(&exhausted, now), Duration::from_secs(30 * 60 + 10));

        assert_eq!(
            tracker.next_action_after_err(&GhError::CommandFailed("net".into()), now),
            PollAction::RetryAfter(Duration::from_secs(2 * 60))
        );
        assert_eq!(
            tracker.next_action_after_err(&GhError::CommandFailed("net".into()), now),
            PollAction::RetryAfter(Duration::from_secs(4 * 60))
        );
        assert_eq!(
            tracker.next_action_after_err(&GhError::CommandFailed("net".into()), now),
            PollAction::RetryAfter(Duration::from_secs(8 * 60))
        );
        assert_eq!(
            tracker.next_action_after_err(&GhError::MissingCli, now),
            PollAction::Stop
        );
        assert_eq!(
            tracker.next_action_after_err(&GhError::NotAuthenticated("nope".into()), now),
            PollAction::Stop
        );
    }

    #[test]
    fn url_validation_and_graphql_error_classification() {
        assert_eq!(safe_url("https://github.com/a/b/pull/1"), Some("https://github.com/a/b/pull/1".into()));
        assert_eq!(safe_url("http://github.com/a/b/pull/1"), None);
        assert_eq!(safe_url("javascript:alert(1)"), None);
        assert_eq!(safe_url("https://"), None);

        let rate_err = json!({ "errors": [{ "type": "RATE_LIMITED", "message": "API rate limit exceeded" }] }).to_string();
        assert!(matches!(parse_main_response(&rate_err), Err(GhError::RateLimited { .. })));

        let auth_err = json!({ "errors": [{ "message": "Bad credentials" }] }).to_string();
        assert!(matches!(parse_main_response(&auth_err), Err(GhError::NotAuthenticated(_))));
        assert!(matches!(parse_main_response("not-json"), Err(GhError::BadResponse(_))));
    }

    #[test]
    fn iso8601_round_trips() {
        let ts = "2026-12-25T14:42:05Z";
        let epoch = parse_iso8601(ts).unwrap();
        assert_eq!(format_iso8601(epoch), ts);
    }

    #[test]
    fn busy_guard_releases_on_drop() {
        let busy = AtomicBool::new(false);
        {
            let g = BusyGuard::try_acquire(&busy).expect("first acquire succeeds");
            assert!(BusyGuard::try_acquire(&busy).is_none());
            drop(g);
        }
        assert!(!busy.load(Ordering::Acquire));
        assert!(BusyGuard::try_acquire(&busy).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn subprocess_timeout_kills_hung_process_and_missing_cli_is_detected() {
        let missing = run_command_with_timeout(
            "/nonexistent/skylight-gh-missing-binary",
            &[],
            b"",
            Duration::from_millis(200),
        );
        assert_eq!(missing, Err(GhError::MissingCli));

        let ok = run_command_with_timeout("sh", &["-c", "cat"], b"{\"ok\":true}", Duration::from_secs(2));
        assert_eq!(ok.unwrap(), "{\"ok\":true}");

        let started = Instant::now();
        let hung = run_command_with_timeout("sh", &["-c", "sleep 30"], b"", Duration::from_millis(120));
        assert!(matches!(hung, Err(GhError::Timeout(_))));
        assert!(started.elapsed() < Duration::from_secs(2), "timeout took {:?}", started.elapsed());
    }

    #[test]
    fn truncation_flags_and_requested_truncation_prevents_false_removals() {
        let mut tracker = Tracker::new();
        let pr_authored = json!({
            "id": "PR_A",
            "number": 1,
            "title": "Authored",
            "url": "https://github.com/org/repo/pull/1",
            "state": "OPEN",
            "merged": false,
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "headRefOid": "sha1",
            "commits": {
                "nodes": [{
                    "commit": {
                        "statusCheckRollup": {
                            "state": "SUCCESS",
                            "contexts": {
                                "pageInfo": { "hasNextPage": true },
                                "nodes": [check_run("CR_1", "ci", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1")]
                            }
                        }
                    }
                }]
            },
            "reviews": {
                "pageInfo": { "hasPreviousPage": true },
                "nodes": []
            }
        });
        let pr_req = json!({
            "id": "PR_R1",
            "number": 11,
            "title": "Requested",
            "url": "https://github.com/org/repo/pull/11",
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "author": { "login": "bob" },
            "timelineItems": {
                "pageInfo": { "hasPreviousPage": true },
                "nodes": []
            }
        });
        let raw0 = json!({
            "data": {
                "viewer": { "login": "octocat" },
                "authored": { "pageInfo": { "hasNextPage": true }, "nodes": [pr_authored] },
                "requested": { "pageInfo": { "hasNextPage": true }, "nodes": [pr_req] },
                "merged": { "pageInfo": { "hasNextPage": true }, "nodes": [] }
            }
        })
        .to_string();
        let s0 = parse_main_response(&raw0).unwrap();
        assert!(s0.truncation.authored);
        assert!(s0.truncation.requested);
        assert!(s0.truncation.merged);
        assert!(s0.truncation.checks);
        assert!(s0.truncation.reviews);
        assert!(s0.truncation.timeline);
        assert!(s0.truncation.any());
        assert!(tracker.apply(&s0, Categories::default(), 1_000).is_empty());

        // PR_R1 rotates off page 1 while `requested` is truncated; PR_A leaves `authored`.
        // Fallback lookup must check PR_A only (not PR_R1), and no ReviewRequestRemoved fires.
        let raw1 = json!({
            "data": {
                "viewer": { "login": "octocat" },
                "authored": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
                "requested": { "pageInfo": { "hasNextPage": true }, "nodes": [] },
                "merged": { "pageInfo": { "hasNextPage": false }, "nodes": [] }
            }
        })
        .to_string();
        let nodes_reply = json!({
            "data": {
                "nodes": [{
                    "__typename": "PullRequest",
                    "id": "PR_A",
                    "number": 1,
                    "title": "Authored",
                    "url": "https://github.com/org/repo/pull/1",
                    "state": "OPEN",
                    "merged": false,
                    "updatedAt": "2026-12-25T14:01:00Z",
                    "repository": { "nameWithOwner": "org/repo" },
                    "timelineItems": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] }
                }]
            }
        })
        .to_string();
        let mock = MockRunner::new(vec![Ok(raw1), Ok(nodes_reply)]);
        let s1 = fetch_snapshot(&mock, &tracker, 1_120).unwrap();
        let reqs = mock.requests.borrow();
        assert_eq!(reqs.len(), 2);
        let nodes_req: Value = serde_json::from_str(&reqs[1]).unwrap();
        assert_eq!(nodes_req["variables"]["ids"], json!(["PR_A"]));
        assert!(tracker.apply(&s1, Categories::default(), 1_120).is_empty());

        // PR_R1 rotates back onto page 1 with no new timeline event -> no false ReviewRequested.
        let s2 = parse_main_response(&raw0).unwrap();
        assert!(tracker.apply(&s2, Categories::default(), 1_240).is_empty());
    }

    #[test]
    fn truncated_checks_surface_hidden_rollup_failure() {
        let mut tracker = Tracker::new();
        let make_pr = |rollup_state: &str| {
            json!({
                "id": "PR_T",
                "number": 5,
                "title": "Many checks",
                "url": "https://github.com/org/repo/pull/5",
                "state": "OPEN",
                "merged": false,
                "updatedAt": "2026-12-25T14:00:00Z",
                "repository": { "nameWithOwner": "org/repo" },
                "headRefOid": "sha9",
                "commits": {
                    "nodes": [{
                        "commit": {
                            "statusCheckRollup": {
                                "state": rollup_state,
                                "contexts": {
                                    "pageInfo": { "hasNextPage": true },
                                    "nodes": [check_run("CR_1", "lint", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1")]
                                }
                            }
                        }
                    }]
                },
                "reviews": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] }
            })
        };

        // Baseline silently records already-passing CR_1 and PENDING rollup.
        let s0 = parse_main_response(&main_fixture(json!([make_pr("PENDING")]), json!([]), json!([]), 4900)).unwrap();
        assert!(tracker.apply(&s0, Categories::default(), 1_000).is_empty());

        // Next poll: CR_1 is unchanged, hidden check past #30 fails -> rollup FAILURE surfaces.
        let s1 = parse_main_response(&main_fixture(json!([make_pr("FAILURE")]), json!([]), json!([]), 4891)).unwrap();
        let alerts = tracker.apply(&s1, Categories::default(), 1_120);
        assert_eq!(alerts.len(), 1);
        assert!(matches!(&alerts[0].kind, AlertKind::CheckFailed { name, .. } if name == "Checks"));
        // Repeat emits zero duplicates.
        assert!(tracker.apply(&s1, Categories::default(), 1_240).is_empty());
    }

    #[test]
    fn partial_graphql_errors_scan_all_entries_and_preserve_missing_sections() {
        let rate_later = json!({
            "data": { "viewer": { "login": "octocat" } },
            "errors": [
                { "message": "Could not resolve optional field" },
                { "type": "RATE_LIMITED", "message": "API rate limit exceeded" }
            ]
        })
        .to_string();
        assert!(matches!(parse_main_response(&rate_later), Err(GhError::RateLimited { .. })));

        let auth_later = json!({
            "data": { "viewer": { "login": "octocat" } },
            "errors": [
                { "message": "Minor partial error" },
                { "message": "HTTP 401 Bad credentials" }
            ]
        })
        .to_string();
        assert!(matches!(parse_main_response(&auth_later), Err(GhError::NotAuthenticated(_))));

        // Healthy baseline with 1 authored PR.
        let mut tracker = Tracker::new();
        let s0 = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                10,
                "sha1",
                json!([check_run("CR_1", "ci", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1")]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4900,
        ))
        .unwrap();
        assert!(tracker.apply(&s0, Categories::default(), 1_000).is_empty());

        // Partial error sets `authored: null`: tracking state must survive and cadence stays active.
        let partial = json!({
            "data": {
                "viewer": { "login": "octocat" },
                "authored": null,
                "requested": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
                "merged": { "pageInfo": { "hasNextPage": false }, "nodes": [] }
            },
            "errors": [{ "message": "timeout resolving authored search" }]
        })
        .to_string();
        let s1 = parse_main_response(&partial).unwrap();
        assert!(s1.authored_missing);
        assert!(tracker.missing_pr_ids(&s1).is_empty());
        assert_eq!(tracker.next_interval_after_ok(&s1, 1_120), INTERVAL_ACTIVE);
        assert!(tracker.apply(&s1, Categories::default(), 1_120).is_empty());
        assert_eq!(tracker.tracked_count(), 1);

        // Next healthy poll with unchanged PR_1 emits zero duplicate alerts.
        assert!(tracker.apply(&s0, Categories::default(), 1_240).is_empty());

        // A brand-new tracker receiving a partial first poll must NOT mark itself baselined yet.
        let mut fresh = Tracker::new();
        assert!(fresh.apply(&s1, Categories::default(), 1_000).is_empty());
        assert!(!fresh.is_baselined());
        assert!(fresh.apply(&s0, Categories::default(), 1_120).is_empty());
        assert!(fresh.is_baselined());
    }

    #[test]
    fn failed_check_becoming_success_and_same_commit_rerun_and_multiple_checks() {
        let mut tracker = Tracker::new();
        // Baseline: PR with 2 checks on same commit (CR_1 failing, CR_2 passing).
        let s0 = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                10,
                "sha1",
                json!([
                    check_run("CR_1", "test", "COMPLETED", Some("FAILURE"), "https://github.com/org/repo/runs/1"),
                    check_run("CR_2", "lint", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/2")
                ]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4900,
        ))
        .unwrap();
        assert!(tracker.apply(&s0, Categories::default(), 1_000).is_empty());

        // Poll 1:
        // - CR_1 updates in-place from FAILURE -> SUCCESS on same commit
        // - CR_3 is a GitHub Actions rerun of "test" on the exact same commit (new node ID)
        // - SC_1 is a new StatusContext on the same commit
        let s1 = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                10,
                "sha1",
                json!([
                    check_run("CR_1", "test", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1"),
                    check_run("CR_2", "lint", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/2"),
                    check_run("CR_3", "test", "COMPLETED", Some("FAILURE"), "https://github.com/org/repo/runs/3"),
                    status_ctx("SC_1", "deploy/preview", "SUCCESS", "https://ci.example/preview")
                ]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4891,
        ))
        .unwrap();
        let alerts = tracker.apply(&s1, Categories::default(), 1_120);
        assert_eq!(alerts.len(), 3);
        assert!(alerts.iter().any(|a| a.dedupe_key == "check:PR_1:sha1:CR_1:success"));
        assert!(alerts.iter().any(|a| a.dedupe_key == "check:PR_1:sha1:CR_3:failure"));
        assert!(alerts.iter().any(|a| a.dedupe_key == "check:PR_1:sha1:SC_1:success"));

        // Exact repeated snapshot emits zero alerts.
        assert!(tracker.apply(&s1, Categories::default(), 1_240).is_empty());

        // Rerun passes on same commit (new CR_4 node ID, same name "test").
        let s2 = parse_main_response(&main_fixture(
            json!([pr_node(
                "PR_1",
                10,
                "sha1",
                json!([
                    check_run("CR_1", "test", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/1"),
                    check_run("CR_2", "lint", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/2"),
                    check_run("CR_3", "test", "COMPLETED", Some("FAILURE"), "https://github.com/org/repo/runs/3"),
                    check_run("CR_4", "test", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/4"),
                    status_ctx("SC_1", "deploy/preview", "SUCCESS", "https://ci.example/preview")
                ]),
                json!([])
            )]),
            json!([]),
            json!([]),
            4882,
        ))
        .unwrap();
        let rerun_alerts = tracker.apply(&s2, Categories::default(), 1_360);
        assert_eq!(rerun_alerts.len(), 1);
        assert_eq!(rerun_alerts[0].dedupe_key, "check:PR_1:sha1:CR_4:success");
    }

    #[test]
    fn team_review_requests_are_told_and_leaving_the_list_is_not_a_removal() {
        let mut tracker = Tracker::new();
        let empty = parse_main_response(&main_fixture(json!([]), json!([]), json!([]), 4900)).unwrap();
        assert!(tracker.apply(&empty, Categories::default(), 1_000).is_empty());

        // Two PRs both numbered #7 in different repositories enter `requested` via Team.
        let req_a = json!({
            "id": "PR_REPO_A_7",
            "number": 7,
            "title": "A #7",
            "url": "https://github.com/org/repo-a/pull/7",
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo-a" },
            "author": { "login": "bob" },
            "timelineItems": {
                "pageInfo": { "hasPreviousPage": false },
                "nodes": [{
                    "__typename": "ReviewRequestedEvent",
                    "id": "TL_TEAM_A",
                    "createdAt": "2026-12-25T14:00:00Z",
                    "requestedReviewer": { "__typename": "Team", "slug": "core", "name": "Core" }
                }]
            }
        });
        let req_b = json!({
            "id": "PR_REPO_B_7",
            "number": 7,
            "title": "B #7",
            "url": "https://github.com/org/repo-b/pull/7",
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo-b" },
            "author": { "login": "carol" },
            "timelineItems": {
                "pageInfo": { "hasPreviousPage": false },
                "nodes": [{
                    "__typename": "ReviewRequestedEvent",
                    "id": "TL_TEAM_B",
                    "createdAt": "2026-12-25T14:00:00Z",
                    "requestedReviewer": { "__typename": "Team", "slug": "core", "name": "Core" }
                }]
            }
        });
        let s1 = parse_main_response(&main_fixture(json!([]), json!([req_a, req_b]), json!([]), 4890)).unwrap();
        let req_alerts = tracker.apply(&s1, Categories::default(), 1_120);
        assert_eq!(req_alerts.len(), 2);
        assert!(req_alerts.iter().all(|a| a.kind == AlertKind::ReviewRequested));

        // Both leave `requested` while still OPEN at the exact same updatedAt.
        let mock = MockRunner::new(vec![
            Ok(main_fixture(json!([]), json!([]), json!([]), 4880)),
            Ok(json!({
                "data": {
                    "rateLimit": { "cost": 1, "remaining": 4879, "limit": 5000, "used": 121, "nodeCount": 2, "resetAt": "2026-12-25T15:30:00Z" },
                    "nodes": [
                        {
                            "__typename": "PullRequest",
                            "id": "PR_REPO_A_7",
                            "number": 7,
                            "title": "A #7",
                            "url": "https://github.com/org/repo-a/pull/7",
                            "state": "OPEN",
                            "merged": false,
                            "updatedAt": "2026-12-25T14:05:00Z",
                            "repository": { "nameWithOwner": "org/repo-a" },
                            "timelineItems": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] }
                        },
                        {
                            "__typename": "PullRequest",
                            "id": "PR_REPO_B_7",
                            "number": 7,
                            "title": "B #7",
                            "url": "https://github.com/org/repo-b/pull/7",
                            "state": "OPEN",
                            "merged": false,
                            "updatedAt": "2026-12-25T14:05:00Z",
                            "repository": { "nameWithOwner": "org/repo-b" },
                            "timelineItems": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] }
                        }
                    ]
                }
            })
            .to_string()),
        ]);
        let s2 = fetch_snapshot(&mock, &tracker, 1_240).unwrap();
        let rem_alerts = tracker.apply(&s2, Categories::default(), 1_240);
        // Nothing says they were removed: a review also ends a request.
        assert!(rem_alerts.is_empty(), "{rem_alerts:?}");
        assert_eq!(tracker.tracked_count(), 0);
    }

    #[test]
    fn what_is_older_than_the_last_check_is_not_news() {
        let last = parse_iso8601("2026-12-25T18:00:00Z").unwrap();
        let mut tracker = Tracker::new();
        let empty = parse_main_response(&main_fixture(json!([]), json!([]), json!([]), 4900)).unwrap();
        assert!(tracker.apply(&empty, Categories::default(), last).is_empty());

        // The fixtures are from 14:00, hours before the last check.
        let review = |id: &str, at: &str| json!({
            "id": id, "state": "APPROVED", "submittedAt": at,
            "url": "https://github.com/org/repo/pull/5", "author": { "login": "alice" }
        });
        let request = |id: &str, event: &str, at: &str| json!({
            "id": id, "number": 6, "title": "Ask", "url": "https://github.com/org/repo/pull/6",
            "repository": { "nameWithOwner": "org/repo" },
            "timelineItems": { "nodes": [{
                "__typename": "ReviewRequestedEvent", "id": event, "createdAt": at,
                "requestedReviewer": { "__typename": "User", "login": "octocat" }
            }] }
        });
        let checks = json!([check_run("CR_OLD", "build", "COMPLETED", Some("FAILURE"), "https://github.com/org/repo/runs/1")]);
        let back = parse_main_response(&main_fixture(
            json!([pr_node("PR_BACK", 5, "sha", checks.clone(), json!([review("RV_OLD", "2026-12-25T14:00:00Z")]))]),
            json!([request("PR_ASK_OLD", "TL_OLD", "2026-12-25T14:00:00Z")]),
            json!([]),
            4890,
        ))
        .unwrap();
        assert!(tracker.apply(&back, Categories::default(), last + 60).is_empty());

        let later = parse_main_response(&main_fixture(
            json!([pr_node("PR_BACK", 5, "sha", checks, json!([
                review("RV_OLD", "2026-12-25T14:00:00Z"), review("RV_NEW", "2026-12-25T18:01:30Z")
            ]))]),
            json!([request("PR_ASK_NEW", "TL_NEW", "2026-12-25T18:01:30Z")]),
            json!([]),
            4880,
        ))
        .unwrap();
        let kinds: Vec<_> = tracker.apply(&later, Categories::default(), last + 120).into_iter().map(|a| a.kind).collect();
        assert_eq!(kinds, [
            AlertKind::ReviewSubmitted { reviewer: Some("alice".into()), state: ReviewState::Approved },
            AlertKind::ReviewRequested,
        ]);
    }

    #[test]
    fn a_reply_with_data_is_used_although_the_command_failed() {
        let run = |script: &str| run_command_with_timeout("sh", &["-c", script], b"", Duration::from_secs(5));
        let part = run(r#"echo '{"data":{"viewer":null},"errors":[{"message":"no access"}]}'; echo 'gh: no access' >&2; exit 1"#);
        assert!(part.unwrap().contains("viewer"));
        let none = run(r#"echo '{"data":null,"errors":[{"message":"no access"}]}'; echo 'gh: no access' >&2; exit 1"#);
        assert_eq!(none, Err(GhError::CommandFailed("gh: no access".into())));
    }

    #[test]
    fn only_what_was_merged_lately_is_searched() {
        let request = build_main_request(None, 1_000_000);
        let search = request["variables"]["mergedSince"].as_str().unwrap();
        assert!(search.contains(" merged:>=") && !search.contains("updated:>="), "{search}");
    }

    #[test]
    fn fallback_failure_retains_tracked_authored_and_requested() {
        let mut tracker = Tracker::new();
        let req_pr = json!({
            "id": "PR_REQ",
            "number": 8,
            "title": "Req",
            "url": "https://github.com/org/repo/pull/8",
            "updatedAt": "2026-12-25T14:00:00Z",
            "repository": { "nameWithOwner": "org/repo" },
            "author": { "login": "bob" },
            "timelineItems": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] }
        });
        let s0 = parse_main_response(&main_fixture(
            json!([pr_node("PR_AUTH", 9, "sha1", json!([]), json!([]))]),
            json!([req_pr]),
            json!([]),
            4900,
        ))
        .unwrap();
        assert!(tracker.apply(&s0, Categories::default(), 1_000).is_empty());

        let mock = MockRunner::new(vec![
            Ok(main_fixture(json!([]), json!([]), json!([]), 4890)),
            Err(GhError::Timeout(Duration::from_secs(15))),
        ]);
        let s1 = fetch_snapshot(&mock, &tracker, 1_120).unwrap();
        assert!(s1.fallback_failed);
        assert!(tracker.apply(&s1, Categories::default(), 1_120).is_empty());
        assert_eq!(tracker.tracked_count(), 2);
    }

    #[test]
    fn read_bounded_signals_truncation_accurately() {
        let (bytes, truncated) = read_bounded(std::io::Cursor::new(b"12345"), 5);
        assert_eq!(bytes, b"12345");
        assert!(!truncated);

        let (bytes, truncated) = read_bounded(std::io::Cursor::new(b"123456"), 5);
        assert_eq!(bytes, b"12345");
        assert!(truncated);
    }

    #[test]
    fn review_requests_and_reviews_filter_independently() {
        let req_only = Categories { checks: false, review_requests: true, reviews: false, merged: false };
        let rev_only = Categories { checks: false, review_requests: false, reviews: true, merged: false };
        assert!(AlertKind::ReviewRequested.category_enabled(req_only));
        assert!(AlertKind::ReviewRequestRemoved.category_enabled(req_only));
        assert!(!AlertKind::ReviewSubmitted { reviewer: Some("alice".into()), state: ReviewState::Approved }.category_enabled(req_only));

        assert!(!AlertKind::ReviewRequested.category_enabled(rev_only));
        assert!(!AlertKind::ReviewRequestRemoved.category_enabled(rev_only));
        assert!(AlertKind::ReviewSubmitted { reviewer: Some("alice".into()), state: ReviewState::Approved }.category_enabled(rev_only));
    }

    #[test]
    fn worker_lifecycle_check_now_and_missing_or_unauth_states() {
        use std::sync::atomic::AtomicUsize;

        struct ScriptedRunner {
            calls: Arc<AtomicUsize>,
            responses: Mutex<std::collections::VecDeque<Result<String, GhError>>>,
        }

        impl GhRunner for ScriptedRunner {
            fn run_graphql(&self, _: &str) -> Result<String, GhError> {
                self.calls.fetch_add(1, Ordering::AcqRel);
                self.responses
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or_else(|| Ok(main_fixture(json!([]), json!([]), json!([]), 4900)))
            }
        }

        let (tx, rx) = mpsc::channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let runner = ScriptedRunner {
            calls: Arc::clone(&calls),
            responses: Mutex::new(
                [
                    Err(GhError::MissingCli),
                    Err(GhError::NotAuthenticated("not logged into github.com".into())),
                    Ok(main_fixture(json!([]), json!([]), json!([]), 4900)),
                ]
                .into(),
            ),
        };
        let gate = WorkerGate::new();
        let worker = Worker::start_with_runner(
            Categories::default(),
            1,
            Arc::clone(&gate),
            runner,
            move |news| {
                let _ = tx.send(news);
            },
        );

        let wait_status = |pred: &dyn Fn(&GhStatus) -> bool| -> GhStatus {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                let msg = rx.recv_timeout(left).expect("timed out waiting for worker status");
                if let News::Status(s) = msg {
                    if pred(&s) {
                        return s;
                    }
                }
            }
        };

        assert_eq!(wait_status(&|s| matches!(s, GhStatus::MissingCli)), GhStatus::MissingCli);
        // Should stop polling automatically when gh is missing.
        thread::sleep(Duration::from_millis(80));
        assert_eq!(calls.load(Ordering::Acquire), 1);

        // Manual CheckNow retries after MissingCli -> hits NotAuthenticated.
        worker.check_now();
        assert!(matches!(
            wait_status(&|s| matches!(s, GhStatus::NotAuthenticated(_))),
            GhStatus::NotAuthenticated(_)
        ));
        thread::sleep(Duration::from_millis(80));
        assert_eq!(calls.load(Ordering::Acquire), 2);

        // Manual CheckNow retries after NotAuthenticated -> succeeds with silent baseline.
        worker.check_now();
        assert!(matches!(wait_status(&|s| matches!(s, GhStatus::Ok { .. })), GhStatus::Ok { .. }));
        assert_eq!(calls.load(Ordering::Acquire), 3);

        // Updating categories must not trigger an extra poll.
        worker.set_categories(Categories { checks: false, ..Categories::default() });
        thread::sleep(Duration::from_millis(80));
        assert_eq!(calls.load(Ordering::Acquire), 3);

        // Dropping stops the worker promptly and releases the gate.
        drop(worker);
        assert!(!gate.is_busy());
    }

    #[test]
    fn worker_gate_prevents_overlapping_polls_on_rapid_restart() {
        use std::sync::atomic::AtomicUsize;

        struct BlockingRunner {
            entered: mpsc::Sender<()>,
            release: Arc<(Mutex<bool>, Condvar)>,
            active: Arc<AtomicUsize>,
            max_active: Arc<AtomicUsize>,
        }

        impl GhRunner for BlockingRunner {
            fn run_graphql(&self, _: &str) -> Result<String, GhError> {
                let now = self.active.fetch_add(1, Ordering::AcqRel) + 1;
                self.max_active.fetch_max(now, Ordering::AcqRel);
                let _ = self.entered.send(());
                let (lock, cvar) = &*self.release;
                let mut released = lock.lock().unwrap();
                while !*released {
                    released = cvar.wait(released).unwrap();
                }
                self.active.fetch_sub(1, Ordering::AcqRel);
                Ok(main_fixture(json!([]), json!([]), json!([]), 4900))
            }
        }

        let (e1_tx, e1_rx) = mpsc::channel();
        let (e2_tx, e2_rx) = mpsc::channel();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let gate = WorkerGate::new();
        let (out_tx, out_rx) = mpsc::channel();

        let tx1 = out_tx.clone();
        let w1 = Worker::start_with_runner(
            Categories::default(),
            1,
            Arc::clone(&gate),
            BlockingRunner {
                entered: e1_tx,
                release: Arc::clone(&release),
                active: Arc::clone(&active),
                max_active: Arc::clone(&max_active),
            },
            move |news| {
                let _ = tx1.send((1u64, news));
            },
        );
        e1_rx.recv_timeout(Duration::from_secs(2)).expect("w1 did not enter runner");

        // Stop w1 while it is still blocked inside the runner, and start w2 immediately.
        drop(w1);
        let tx2 = out_tx;
        let w2 = Worker::start_with_runner(
            Categories::default(),
            2,
            Arc::clone(&gate),
            BlockingRunner {
                entered: e2_tx,
                release: Arc::clone(&release),
                active: Arc::clone(&active),
                max_active: Arc::clone(&max_active),
            },
            move |news| {
                let _ = tx2.send((2u64, news));
            },
        );

        // w2 must NOT enter the runner while w1 still holds the gate.
        assert!(e2_rx.recv_timeout(Duration::from_millis(120)).is_err());
        assert_eq!(max_active.load(Ordering::Acquire), 1);

        // Release both workers; w1 exits silently without emitting Ok, w2 proceeds cleanly.
        {
            let (lock, cvar) = &*release;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }
        e2_rx.recv_timeout(Duration::from_secs(2)).expect("w2 did not start after w1 exited");
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut saw_w2_ok = false;
        while Instant::now() < deadline {
            if let Ok((gen, News::Status(GhStatus::Ok { .. }))) = out_rx.recv_timeout(Duration::from_millis(100)) {
                assert_eq!(gen, 2, "stopped worker w1 must never emit Ok");
                saw_w2_ok = true;
                break;
            }
        }
        assert!(saw_w2_ok);
        assert_eq!(max_active.load(Ordering::Acquire), 1);
        drop(w2);

        // Stale generation or disabled switch must always be rejected by accept_event.
        assert!(accept_event(2, true, 2));
        assert!(!accept_event(2, true, 1));
        assert!(!accept_event(2, false, 2));
    }

    #[test]
    fn open_pr_url_rejects_unsafe_urls() {
        assert!(!open_pr_url("javascript:alert(1)"));
        assert!(!open_pr_url("http://github.com/org/repo/pull/1"));
        assert!(!open_pr_url(""));
        assert!(!open_pr_url("https://"));
    }

    #[test]
    fn fetch_snapshot_stops_before_nodes_fallback_when_cancelled() {
        struct CancelAfterMain {
            stop: Arc<AtomicBool>,
            calls: Arc<std::sync::atomic::AtomicUsize>,
        }

        impl GhRunner for CancelAfterMain {
            fn run_graphql(&self, _: &str) -> Result<String, GhError> {
                let n = self.calls.fetch_add(1, Ordering::AcqRel) + 1;
                if n == 1 {
                    self.stop.store(true, Ordering::Release);
                    Ok(main_fixture(json!([]), json!([]), json!([]), 4900))
                } else {
                    panic!("NODES_QUERY must not run after stop is set");
                }
            }
        }

        let mut tracker = Tracker::new();
        let baseline = parse_main_response(&main_fixture(
            json!([pr_node("PR_1", 1, "sha1", json!([]), json!([]))]),
            json!([]),
            json!([]),
            4900,
        ))
        .unwrap();
        assert!(tracker.apply(&baseline, Categories::default(), 1_000).is_empty());

        let stop = Arc::new(AtomicBool::new(false));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let runner = CancelAfterMain { stop: Arc::clone(&stop), calls: Arc::clone(&calls) };
        let res = fetch_snapshot_cancellable(&runner, &tracker, 1_120, Some(&stop)).unwrap();
        assert!(res.is_none());
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn check_now_during_active_poll_is_coalesced() {
        struct SlowRunner {
            entered: mpsc::Sender<()>,
            release: Arc<(Mutex<bool>, Condvar)>,
            calls: Arc<std::sync::atomic::AtomicUsize>,
        }

        impl GhRunner for SlowRunner {
            fn run_graphql(&self, _: &str) -> Result<String, GhError> {
                self.calls.fetch_add(1, Ordering::AcqRel);
                let _ = self.entered.send(());
                let (lock, cvar) = &*self.release;
                let mut released = lock.lock().unwrap();
                while !*released {
                    released = cvar.wait(released).unwrap();
                }
                Ok(main_fixture(json!([]), json!([]), json!([]), 4900))
            }
        }

        let (entered_tx, entered_rx) = mpsc::channel();
        let (out_tx, out_rx) = mpsc::channel();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let gate = WorkerGate::new();

        let worker = Worker::start_with_runner(
            Categories::default(),
            1,
            gate,
            SlowRunner {
                entered: entered_tx,
                release: Arc::clone(&release),
                calls: Arc::clone(&calls),
            },
            move |news| {
                let _ = out_tx.send(news);
            },
        );
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        // Spam CheckNow while the first poll is still in flight.
        worker.check_now();
        worker.check_now();
        {
            let (lock, cvar) = &*release;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut saw_ok = false;
        while Instant::now() < deadline {
            if let Ok(News::Status(GhStatus::Ok { .. })) = out_rx.recv_timeout(Duration::from_millis(100)) {
                saw_ok = true;
                break;
            }
        }
        assert!(saw_ok);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(calls.load(Ordering::Acquire), 1, "queued CheckNow clicks during poll must be coalesced");
        drop(worker);
    }

    #[test]
    fn parser_sanitizes_external_text_and_preserves_partial_rate_limit_reset() {
        let dirty = json!({
            "data": {
                "viewer": { "login": "octocat" },
                "authored": {
                    "pageInfo": { "hasNextPage": false },
                    "nodes": [pr_node(
                        "PR_D",
                        99,
                        "sha1",
                        json!([check_run("CR_D", "build\n\u{202e}evil", "COMPLETED", Some("SUCCESS"), "https://github.com/org/repo/runs/9")]),
                        json!([{
                            "id": "REV_D",
                            "state": "COMMENTED",
                            "submittedAt": "2026-12-25T14:00:00Z",
                            "url": "https://github.com/org/repo/pull/99#r1",
                            "author": { "login": "bob\u{0007}" }
                        }])
                    )]
                },
                "requested": { "pageInfo": { "hasNextPage": false }, "nodes": [] },
                "merged": { "pageInfo": { "hasNextPage": false }, "nodes": [] }
            }
        });
        let mut dirty_val = dirty;
        dirty_val["data"]["authored"]["nodes"][0]["title"] = json!("line1\nline2\u{202e}\u{001b}");
        dirty_val["data"]["authored"]["nodes"][0]["repository"]["nameWithOwner"] = json!("org/\rrepo\u{2066}");
        let snap = parse_main_response(&dirty_val.to_string()).unwrap();
        let pr = &snap.authored[0];
        assert!(!pr.title.contains('\n') && !pr.title.contains('\u{202e}') && !pr.title.contains('\u{001b}'));
        assert!(!pr.repo.contains('\r') && !pr.repo.contains('\u{2066}'));
        assert!(!pr.checks[0].name.contains('\n') && !pr.checks[0].name.contains('\u{202e}'));
        assert!(!pr.reviews[0].author.as_deref().unwrap().contains('\u{0007}'));

        let rate_with_reset = json!({
            "data": {
                "rateLimit": {
                    "cost": 1,
                    "remaining": 0,
                    "limit": 5000,
                    "used": 5000,
                    "nodeCount": 0,
                    "resetAt": "2026-12-25T15:30:00Z"
                }
            },
            "errors": [{ "type": "RATE_LIMITED", "message": "API rate limit exceeded\nnow" }]
        })
        .to_string();
        match parse_main_response(&rate_with_reset) {
            Err(GhError::RateLimited { message, reset_at }) => {
                assert!(!message.contains('\n'));
                assert_eq!(reset_at, parse_iso8601("2026-12-25T15:30:00Z"));
            }
            other => panic!("expected RateLimited with reset_at, got {other:?}"),
        }
    }
}
