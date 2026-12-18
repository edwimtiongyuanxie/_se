//! TaskBoard server library.
//!
//! The code is split into three layers on purpose, so each test layer has
//! something meaningful to test:
//!
//! 1. **Pure domain logic** ([`validate_title`], [`urgency_score`],
//!    [`SimpleDate`], [`TaskStore`], ...) — no I/O, covered by Rust unit
//!    tests at the bottom of this file (`cargo test --lib`).
//! 2. **HTTP API** ([`app`]) — thin Axum handlers over the domain logic,
//!    covered by black-box system tests that talk to the real running
//!    server over HTTP (`tests/system/api.test.mjs`, Node.js).
//! 3. **Browser UI** (`client/`, embedded below) — covered by Playwright
//!    headless-browser E2E tests (`tests/e2e/taskboard.spec.js`).
//!    The client itself has no unit tests, by design.

use std::fmt;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    Medium,
    High,
}

impl Priority {
    /// Accepts English (`low`/`medium`/`high`, case-insensitive) and the
    /// Chinese labels used by the UI (`低`/`中`/`高`).
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "low" | "低" => Ok(Self::Low),
            "medium" | "中" => Ok(Self::Medium),
            "high" | "高" => Ok(Self::High),
            other => Err(DomainError::Validation(format!(
                "priority 必須是 low、medium 或 high，收到：{other}"
            ))),
        }
    }

    fn base_score(self) -> i32 {
        match self {
            Self::Low => 10,
            Self::Medium => 30,
            Self::High => 60,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub category: String,
    pub priority: Priority,
    /// `YYYY-MM-DD`, or `None` when the task has no due date.
    pub due_date: Option<String>,
    pub done: bool,
}

/// A task plus the fields derived from "today" at read time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskView {
    #[serde(flatten)]
    pub task: Task,
    pub urgency_score: i32,
    pub overdue: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Stats {
    pub total: usize,
    pub pending: usize,
    pub done: usize,
    pub overdue: usize,
    /// 0.0–100.0, one decimal place. 0.0 when there are no tasks.
    pub completion_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    Validation(String),
    NotFound(u64),
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(message) => write!(f, "{message}"),
            Self::NotFound(id) => write!(f, "找不到 id={id} 的任務"),
        }
    }
}

impl std::error::Error for DomainError {}

// ---------------------------------------------------------------------------
// Dates (no chrono dependency: just the calendar math this app needs)
// ---------------------------------------------------------------------------

/// A calendar date. Field order makes the derived `Ord` chronological.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SimpleDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl SimpleDate {
    /// Strictly parses `YYYY-MM-DD` and rejects impossible dates such as
    /// `2026-02-30` (including leap-year rules).
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        let invalid = || {
            DomainError::Validation(format!(
                "due_date 必須是有效的 YYYY-MM-DD 日期，收到：{raw}"
            ))
        };
        let mut parts = raw.trim().split('-');
        let (Some(y), Some(m), Some(d), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid());
        };
        if y.len() != 4 || m.len() != 2 || d.len() != 2 {
            return Err(invalid());
        }
        let year: i32 = y.parse().map_err(|_| invalid())?;
        let month: u32 = m.parse().map_err(|_| invalid())?;
        let day: u32 = d.parse().map_err(|_| invalid())?;
        if !(2000..=2100).contains(&year) || !(1..=12).contains(&month) {
            return Err(invalid());
        }
        if day == 0 || day > days_in_month(year, month) {
            return Err(invalid());
        }
        Ok(Self { year, month, day })
    }

    /// Days since 1970-01-01 (Howard Hinnant's `days_from_civil`).
    pub fn to_days(self) -> i64 {
        let y = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        } as i64;
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = ((self.month + 9) % 12) as i64;
        let doy = (153 * mp + 2) / 5 + self.day as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// Inverse of [`Self::to_days`] (`civil_from_days`).
    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = if month <= 2 { y + 1 } else { y } as i32;
        Self { year, month, day }
    }

    /// `self - other` in days (positive when `self` is later).
    pub fn days_since(self, other: Self) -> i64 {
        self.to_days() - other.to_days()
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Today in UTC. Tests pin "today" via `TODAY_OVERRIDE` instead, so
/// overdue/urgency assertions never depend on the wall clock.
pub fn today_utc() -> SimpleDate {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    SimpleDate::from_days(secs.div_euclid(86_400))
}

// ---------------------------------------------------------------------------
// Pure domain rules
// ---------------------------------------------------------------------------

pub const MAX_TITLE_CHARS: usize = 80;
pub const MAX_CATEGORY_CHARS: usize = 24;
pub const DEFAULT_CATEGORY: &str = "一般";

pub fn validate_title(raw: Option<&str>) -> Result<String, DomainError> {
    let title = raw.unwrap_or("").trim();
    if title.is_empty() {
        return Err(DomainError::Validation("title 不可為空".to_string()));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(DomainError::Validation(format!(
            "title 最多 {MAX_TITLE_CHARS} 個字"
        )));
    }
    Ok(title.to_string())
}

pub fn validate_category(raw: Option<&str>) -> Result<String, DomainError> {
    let category = raw.unwrap_or("").trim();
    if category.is_empty() {
        return Ok(DEFAULT_CATEGORY.to_string());
    }
    if category.chars().count() > MAX_CATEGORY_CHARS {
        return Err(DomainError::Validation(format!(
            "category 最多 {MAX_CATEGORY_CHARS} 個字"
        )));
    }
    Ok(category.to_string())
}

pub fn validate_due_date(raw: Option<&str>) -> Result<Option<String>, DomainError> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(value) => {
            SimpleDate::parse(value)?;
            Ok(Some(value.to_string()))
        }
    }
}

pub fn is_overdue(task: &Task, today: SimpleDate) -> bool {
    if task.done {
        return false;
    }
    match &task.due_date {
        Some(due) => SimpleDate::parse(due).map(|d| d < today).unwrap_or(false),
        None => false,
    }
}

/// How urgently a pending task wants attention. Higher = sooner.
/// Done tasks always score 0 so they sink to the bottom of the list.
pub fn urgency_score(task: &Task, today: SimpleDate) -> i32 {
    if task.done {
        return 0;
    }
    let mut score = task.priority.base_score();
    if let Some(due) = &task.due_date {
        if let Ok(due) = SimpleDate::parse(due) {
            let days_until_due = due.days_since(today);
            score += match days_until_due {
                d if d < 0 => 40 + ((-d).min(10) as i32) * 2, // overdue
                0 => 30,                                       // due today
                1..=3 => 15,
                4..=7 => 5,
                _ => 0,
            };
        }
    }
    score
}

pub fn completion_rate(done: usize, total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }
    ((done as f64 / total as f64) * 1000.0).round() / 10.0
}

// ---------------------------------------------------------------------------
// In-memory store (the "database" for this demo; swap for SQLite later)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct TaskStore {
    next_id: u64,
    tasks: Vec<Task>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Pending,
    Done,
}

impl StatusFilter {
    pub fn parse(raw: Option<&str>) -> Result<Self, DomainError> {
        match raw.unwrap_or("all") {
            "all" => Ok(Self::All),
            "pending" => Ok(Self::Pending),
            "done" => Ok(Self::Done),
            other => Err(DomainError::Validation(format!(
                "status 必須是 all、pending 或 done，收到：{other}"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TaskFilter {
    pub status: StatusFilter,
    pub query: String,
    pub priority: Option<Priority>,
}

impl Default for TaskFilter {
    fn default() -> Self {
        Self {
            status: StatusFilter::All,
            query: String::new(),
            priority: None,
        }
    }
}

pub struct NewTask {
    pub title: Option<String>,
    pub category: Option<String>,
    pub priority: Option<String>,
    pub due_date: Option<String>,
}

impl TaskStore {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            tasks: Vec::new(),
        }
    }

    pub fn create(&mut self, input: NewTask) -> Result<Task, DomainError> {
        let task = Task {
            id: self.next_id,
            title: validate_title(input.title.as_deref())?,
            category: validate_category(input.category.as_deref())?,
            priority: match input.priority.as_deref() {
                Some(raw) => Priority::parse(raw)?,
                None => Priority::Medium,
            },
            due_date: validate_due_date(input.due_date.as_deref())?,
            done: false,
        };
        self.next_id += 1;
        self.tasks.push(task.clone());
        Ok(task)
    }

    pub fn update(
        &mut self,
        id: u64,
        done: Option<bool>,
        title: Option<String>,
        priority: Option<String>,
    ) -> Result<Task, DomainError> {
        // Validate everything before mutating, so a bad request never
        // leaves a half-updated task behind.
        let new_title = title.as_deref().map(|t| validate_title(Some(t))).transpose()?;
        let new_priority = priority.as_deref().map(Priority::parse).transpose()?;
        let task = self
            .tasks
            .iter_mut()
            .find(|task| task.id == id)
            .ok_or(DomainError::NotFound(id))?;
        if let Some(done) = done {
            task.done = done;
        }
        if let Some(title) = new_title {
            task.title = title;
        }
        if let Some(priority) = new_priority {
            task.priority = priority;
        }
        Ok(task.clone())
    }

    pub fn delete(&mut self, id: u64) -> Result<(), DomainError> {
        let before = self.tasks.len();
        self.tasks.retain(|task| task.id != id);
        if self.tasks.len() == before {
            return Err(DomainError::NotFound(id));
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.tasks.clear();
        self.next_id = 1;
    }

    /// Filtered, sorted view: pending first by urgency (desc), then due
    /// date (asc, no-date last), then id; done tasks last.
    pub fn list(&self, filter: &TaskFilter, today: SimpleDate) -> Vec<TaskView> {
        let query = filter.query.trim().to_lowercase();
        let mut views: Vec<TaskView> = self
            .tasks
            .iter()
            .filter(|task| match filter.status {
                StatusFilter::All => true,
                StatusFilter::Pending => !task.done,
                StatusFilter::Done => task.done,
            })
            .filter(|task| filter.priority.is_none_or(|p| task.priority == p))
            .filter(|task| {
                query.is_empty()
                    || task.title.to_lowercase().contains(&query)
                    || task.category.to_lowercase().contains(&query)
            })
            .map(|task| TaskView {
                urgency_score: urgency_score(task, today),
                overdue: is_overdue(task, today),
                task: task.clone(),
            })
            .collect();
        views.sort_by(|a, b| {
            a.task
                .done
                .cmp(&b.task.done)
                .then_with(|| b.urgency_score.cmp(&a.urgency_score))
                .then_with(|| match (&a.task.due_date, &b.task.due_date) {
                    (Some(x), Some(y)) => x.cmp(y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
                .then_with(|| a.task.id.cmp(&b.task.id))
        });
        views
    }

    pub fn stats(&self, today: SimpleDate) -> Stats {
        let total = self.tasks.len();
        let done = self.tasks.iter().filter(|task| task.done).count();
        Stats {
            total,
            pending: total - done,
            done,
            overdue: self
                .tasks
                .iter()
                .filter(|task| is_overdue(task, today))
                .count(),
            completion_rate: completion_rate(done, total),
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP layer (thin handlers; all rules live above)
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct AppState {
    store: Arc<RwLock<TaskStore>>,
    allow_test_reset: bool,
    today_override: Option<SimpleDate>,
}

impl AppState {
    pub fn from_env() -> Self {
        Self {
            store: Arc::new(RwLock::new(TaskStore::new())),
            allow_test_reset: std::env::var("ALLOW_TEST_RESET").is_ok_and(|v| v == "1"),
            today_override: std::env::var("TODAY_OVERRIDE")
                .ok()
                .and_then(|v| SimpleDate::parse(&v).ok()),
        }
    }

    fn today(&self) -> SimpleDate {
        self.today_override.unwrap_or_else(today_utc)
    }
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

fn error_response(error: DomainError) -> Response {
    let status = match error {
        DomainError::Validation(_) => StatusCode::BAD_REQUEST,
        DomainError::NotFound(_) => StatusCode::NOT_FOUND,
    };
    (
        status,
        Json(ErrorBody {
            error: error.to_string(),
        }),
    )
        .into_response()
}

#[derive(Deserialize)]
struct CreateTaskRequest {
    title: Option<String>,
    category: Option<String>,
    priority: Option<String>,
    due_date: Option<String>,
}

#[derive(Deserialize)]
struct PatchTaskRequest {
    done: Option<bool>,
    title: Option<String>,
    priority: Option<String>,
}

#[derive(Deserialize)]
struct ListQuery {
    status: Option<String>,
    q: Option<String>,
    priority: Option<String>,
}

#[derive(Serialize)]
struct ListResponse {
    tasks: Vec<TaskView>,
    stats: Stats,
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "taskboard",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn list_tasks(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> Result<Json<ListResponse>, Response> {
    let filter = TaskFilter {
        status: StatusFilter::parse(query.status.as_deref()).map_err(error_response)?,
        query: query.q.unwrap_or_default(),
        priority: query
            .priority
            .as_deref()
            .map(Priority::parse)
            .transpose()
            .map_err(error_response)?,
    };
    let store = state.store.read().unwrap();
    Ok(Json(ListResponse {
        tasks: store.list(&filter, state.today()),
        stats: store.stats(state.today()),
    }))
}

async fn create_task(
    State(state): State<AppState>,
    Json(body): Json<CreateTaskRequest>,
) -> Result<Response, Response> {
    let mut store = state.store.write().unwrap();
    let task = store
        .create(NewTask {
            title: body.title,
            category: body.category,
            priority: body.priority,
            due_date: body.due_date,
        })
        .map_err(error_response)?;
    let view = TaskView {
        urgency_score: urgency_score(&task, state.today()),
        overdue: is_overdue(&task, state.today()),
        task,
    };
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

async fn patch_task(
    State(state): State<AppState>,
    Path(id): Path<u64>,
    Json(body): Json<PatchTaskRequest>,
) -> Result<Json<TaskView>, Response> {
    if body.done.is_none() && body.title.is_none() && body.priority.is_none() {
        return Err(error_response(DomainError::Validation(
            "沒有要更新的欄位（done / title / priority）".to_string(),
        )));
    }
    let mut store = state.store.write().unwrap();
    let task = store
        .update(id, body.done, body.title, body.priority)
        .map_err(error_response)?;
    Ok(Json(TaskView {
        urgency_score: urgency_score(&task, state.today()),
        overdue: is_overdue(&task, state.today()),
        task,
    }))
}

async fn delete_task(
    State(state): State<AppState>,
    Path(id): Path<u64>,
) -> Result<StatusCode, Response> {
    state
        .store
        .write()
        .unwrap()
        .delete(id)
        .map_err(error_response)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stats(State(state): State<AppState>) -> Json<Stats> {
    Json(state.store.read().unwrap().stats(state.today()))
}

/// Test-only escape hatch. Disabled unless the server was started with
/// `ALLOW_TEST_RESET=1` (the system/E2E test harnesses do this; a normal
/// `cargo run` does not, and the route then answers 404).
async fn test_reset(State(state): State<AppState>) -> Response {
    if !state.allow_test_reset {
        return (
            StatusCode::NOT_FOUND,
            Json(ErrorBody {
                error: "not found".to_string(),
            }),
        )
            .into_response();
    }
    state.store.write().unwrap().clear();
    StatusCode::NO_CONTENT.into_response()
}

fn static_file(content_type: &'static str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(|| async { static_file("text/html; charset=utf-8", include_str!("../../client/index.html")) }))
        .route("/app.js", get(|| async { static_file("text/javascript; charset=utf-8", include_str!("../../client/app.js")) }))
        .route("/styles.css", get(|| async { static_file("text/css; charset=utf-8", include_str!("../../client/styles.css")) }))
        .route("/favicon.ico", get(|| async { StatusCode::NO_CONTENT }))
        .route("/api/health", get(health))
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route("/api/tasks/{id}", patch(patch_task).delete(delete_task))
        .route("/api/stats", get(stats))
        .route("/api/test/reset", post(test_reset))
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Unit tests (layer 1): pure domain logic, no server, no network, no clock.
// Run with: cargo test --lib
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn date(raw: &str) -> SimpleDate {
        SimpleDate::parse(raw).unwrap()
    }

    fn task(priority: Priority, due_date: Option<&str>, done: bool) -> Task {
        Task {
            id: 1,
            title: "測試任務".to_string(),
            category: DEFAULT_CATEGORY.to_string(),
            priority,
            due_date: due_date.map(str::to_string),
            done,
        }
    }

    fn new_task(title: &str) -> NewTask {
        NewTask {
            title: Some(title.to_string()),
            category: None,
            priority: None,
            due_date: None,
        }
    }

    #[test]
    fn title_is_trimmed() {
        assert_eq!(validate_title(Some("  交報告  ")).unwrap(), "交報告");
    }

    #[test]
    fn empty_or_missing_title_is_rejected() {
        assert!(validate_title(None).is_err());
        assert!(validate_title(Some("")).is_err());
        assert!(validate_title(Some("   ")).is_err());
    }

    #[test]
    fn title_length_limit_counts_characters_not_bytes() {
        // 80 Chinese characters = 240 UTF-8 bytes; must still pass.
        assert!(validate_title(Some(&"字".repeat(80))).is_ok());
        assert!(validate_title(Some(&"字".repeat(81))).is_err());
    }

    #[test]
    fn category_defaults_and_is_capped() {
        assert_eq!(validate_category(None).unwrap(), "一般");
        assert_eq!(validate_category(Some("  學校 ")).unwrap(), "學校");
        assert!(validate_category(Some(&"類".repeat(25))).is_err());
    }

    #[test]
    fn priority_accepts_english_and_chinese() {
        assert_eq!(Priority::parse("HIGH").unwrap(), Priority::High);
        assert_eq!(Priority::parse(" medium ").unwrap(), Priority::Medium);
        assert_eq!(Priority::parse("低").unwrap(), Priority::Low);
        assert!(Priority::parse("urgent").is_err());
    }

    #[test]
    fn due_date_must_be_a_real_calendar_date() {
        assert!(SimpleDate::parse("2026-12-18").is_ok());
        assert!(SimpleDate::parse("2026-02-30").is_err());
        assert!(SimpleDate::parse("2026-13-01").is_err());
        assert!(SimpleDate::parse("18/12/2026").is_err());
        assert!(SimpleDate::parse("2026-2-3").is_err());
    }

    #[test]
    fn leap_year_rules() {
        assert!(SimpleDate::parse("2028-02-29").is_ok()); // divisible by 4
        assert!(SimpleDate::parse("2026-02-29").is_err());
        assert!(SimpleDate::parse("2000-02-29").is_ok()); // divisible by 400
        assert!(SimpleDate::parse("2100-02-29").is_err()); // divisible by 100 only
    }

    #[test]
    fn date_day_conversion_round_trips() {
        for raw in ["2000-01-01", "2000-02-29", "2026-12-18", "2099-12-31"] {
            let parsed = date(raw);
            assert_eq!(SimpleDate::from_days(parsed.to_days()), parsed, "{raw}");
        }
        // Epoch anchor: 1970-01-01 is day 0, so 2000-01-01 is day 10957.
        // (parse() itself only accepts due dates in 2000..=2100.)
        assert_eq!(SimpleDate::from_days(0), SimpleDate { year: 1970, month: 1, day: 1 });
        assert_eq!(date("2000-01-01").to_days(), 10_957);
        assert_eq!(date("2026-12-18").days_since(date("2026-12-11")), 7);
    }

    #[test]
    fn overdue_means_pending_and_due_before_today() {
        let today = date("2026-12-18");
        assert!(is_overdue(&task(Priority::Low, Some("2026-12-17"), false), today));
        assert!(!is_overdue(&task(Priority::Low, Some("2026-12-18"), false), today));
        assert!(!is_overdue(&task(Priority::Low, Some("2026-12-17"), true), today));
        assert!(!is_overdue(&task(Priority::Low, None, false), today));
    }

    #[test]
    fn urgency_rewards_priority_and_near_due_dates() {
        let today = date("2026-12-18");
        let high_today = urgency_score(&task(Priority::High, Some("2026-12-18"), false), today);
        let low_today = urgency_score(&task(Priority::Low, Some("2026-12-18"), false), today);
        let high_far = urgency_score(&task(Priority::High, Some("2027-01-18"), false), today);
        assert!(high_today > low_today);
        assert!(high_today > high_far);
        assert_eq!(high_today, 60 + 30);
    }

    #[test]
    fn urgency_overdue_bonus_is_capped_and_done_scores_zero() {
        let today = date("2026-12-18");
        // 30 days overdue: bonus caps at 40 + 10*2 = 60, not 40 + 30*2.
        let long_overdue =
            urgency_score(&task(Priority::Medium, Some("2026-11-18"), false), today);
        assert_eq!(long_overdue, 30 + 60);
        assert_eq!(
            urgency_score(&task(Priority::High, Some("2026-12-01"), true), today),
            0
        );
    }

    #[test]
    fn completion_rate_handles_empty_and_rounds() {
        assert_eq!(completion_rate(0, 0), 0.0);
        assert_eq!(completion_rate(1, 3), 33.3);
        assert_eq!(completion_rate(3, 3), 100.0);
    }

    #[test]
    fn store_create_assigns_ids_and_defaults() {
        let mut store = TaskStore::new();
        let first = store.create(new_task("第一件")).unwrap();
        let second = store.create(new_task("第二件")).unwrap();
        assert_eq!((first.id, second.id), (1, 2));
        assert_eq!(first.priority, Priority::Medium);
        assert_eq!(first.category, "一般");
        assert!(!first.done);
    }

    #[test]
    fn store_create_rejects_invalid_input_without_consuming_id() {
        let mut store = TaskStore::new();
        assert!(store.create(new_task("   ")).is_err());
        let task = store.create(new_task("有效的")).unwrap();
        assert_eq!(task.id, 1);
    }

    #[test]
    fn store_update_and_delete_report_missing_ids() {
        let mut store = TaskStore::new();
        let created = store.create(new_task("待辦")).unwrap();
        let updated = store.update(created.id, Some(true), None, None).unwrap();
        assert!(updated.done);
        assert_eq!(
            store.update(999, Some(true), None, None),
            Err(DomainError::NotFound(999))
        );
        assert!(store.delete(created.id).is_ok());
        assert_eq!(store.delete(created.id), Err(DomainError::NotFound(created.id)));
    }

    #[test]
    fn store_failed_update_does_not_half_apply() {
        let mut store = TaskStore::new();
        let created = store.create(new_task("原本標題")).unwrap();
        // done=true is fine but the title is invalid: nothing may change.
        assert!(store
            .update(created.id, Some(true), Some("   ".to_string()), None)
            .is_err());
        let listed = store.list(&TaskFilter::default(), date("2026-12-18"));
        assert_eq!(listed[0].task.title, "原本標題");
        assert!(!listed[0].task.done);
    }

    #[test]
    fn store_list_filters_searches_and_sorts_by_urgency() {
        let mut store = TaskStore::new();
        let mut low = new_task("買牛奶");
        low.priority = Some("low".to_string());
        store.create(low).unwrap();
        let mut urgent = new_task("交期末報告");
        urgent.priority = Some("high".to_string());
        urgent.due_date = Some("2026-12-18".to_string());
        urgent.category = Some("學校".to_string());
        store.create(urgent).unwrap();
        let done = store.create(new_task("已完成的事")).unwrap();
        store.update(done.id, Some(true), None, None).unwrap();

        let today = date("2026-12-18");
        let all = store.list(&TaskFilter::default(), today);
        assert_eq!(all[0].task.title, "交期末報告"); // most urgent first
        assert_eq!(all[2].task.title, "已完成的事"); // done sinks last

        let pending = store.list(
            &TaskFilter {
                status: StatusFilter::Pending,
                ..TaskFilter::default()
            },
            today,
        );
        assert_eq!(pending.len(), 2);

        let searched = store.list(
            &TaskFilter {
                query: "學校".to_string(),
                ..TaskFilter::default()
            },
            today,
        );
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].task.title, "交期末報告");
    }

    #[test]
    fn store_stats_counts_overdue_pending_only() {
        let mut store = TaskStore::new();
        let mut overdue = new_task("過期的");
        overdue.due_date = Some("2026-12-01".to_string());
        store.create(overdue).unwrap();
        let done = store.create(new_task("做完的")).unwrap();
        store.update(done.id, Some(true), None, None).unwrap();
        store.create(new_task("普通的")).unwrap();

        let stats = store.stats(date("2026-12-18"));
        assert_eq!(stats.total, 3);
        assert_eq!(stats.done, 1);
        assert_eq!(stats.pending, 2);
        assert_eq!(stats.overdue, 1);
        assert_eq!(stats.completion_rate, 33.3);
    }

    #[test]
    fn status_filter_parsing() {
        assert_eq!(StatusFilter::parse(None).unwrap(), StatusFilter::All);
        assert_eq!(StatusFilter::parse(Some("done")).unwrap(), StatusFilter::Done);
        assert!(StatusFilter::parse(Some("archived")).is_err());
    }
}
