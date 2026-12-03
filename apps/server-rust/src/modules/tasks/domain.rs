//! The tasks module's shared domain, the counterpart of `internal/modules/tasks/domain`: the task, its
//! status and priority, and the listing vocabulary every feature uses. Depends on nothing but `shared`.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::shared::pagination::{self, Cursor};

/// The client message for a missing or foreign task (identical to Go's).
pub const NOT_FOUND_MESSAGE: &str = "task not found";

/// Cap of `total_count` on a first page: a larger match set reports exactly this, meaning "at least".
pub const MAX_COUNTED_TASKS: i64 = 10_000;

/// Unix seconds of 0001-01-01T00:00:00Z, the sort key of a task without a due date. Must match the
/// sentinel `to_timestamp(-62135596800)` in the SQL and Go's `noDueSortKey`.
pub const NO_DUE_UNIX_SECONDS: i64 = -62_135_596_800;

/// The due-date sort key of a task without one.
#[must_use]
pub fn no_due_sort_key() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(NO_DUE_UNIX_SECONDS).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// A task's state. It only moves through Complete/Reopen, never through Update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not started.
    Todo,
    /// Started.
    InProgress,
    /// Completed; `completed_at` is set exactly then.
    Done,
}

impl Status {
    /// The database value (`tasks.status`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Done => "done",
        }
    }

    /// Parses the database value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "todo" => Some(Self::Todo),
            "in_progress" => Some(Self::InProgress),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

/// A task's priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Low.
    Low,
    /// Medium.
    Medium,
    /// High.
    High,
    /// Urgent.
    Urgent,
}

impl Priority {
    /// The database value (`tasks.priority`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }

    /// Parses the database value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "urgent" => Some(Self::Urgent),
            _ => None,
        }
    }
}

/// One task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Id.
    pub id: Uuid,
    /// Owner.
    pub user_id: Uuid,
    /// 1..200 characters.
    pub title: String,
    /// Up to 4000 characters.
    pub description: String,
    /// State.
    pub status: Status,
    /// Priority.
    pub priority: Priority,
    /// Optional due date.
    pub due_date: Option<OffsetDateTime>,
    /// Set exactly when `status` is `Done`.
    pub completed_at: Option<OffsetDateTime>,
    /// Creation time.
    pub created_at: OffsetDateTime,
    /// Last change.
    pub updated_at: OffsetDateTime,
    /// Bumped on every mutation (optimistic concurrency).
    pub version: i32,
}

/// The column a list is ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortBy {
    /// `created_at` (default).
    #[default]
    CreatedAt,
    /// `due_date`, tasks without one first ascending / last descending.
    DueDate,
}

/// The direction of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Ascending.
    Asc,
    /// Descending (default).
    #[default]
    Desc,
}

/// One keyset page of a user's tasks. `after` is the cursor decoded from the page token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListParams {
    /// Owner; every query filters by it.
    pub user_id: Uuid,
    /// Empty means any status.
    pub statuses: Vec<Status>,
    /// Empty means any priority.
    pub priorities: Vec<Priority>,
    /// Case-insensitive substring of title or description; LIKE wildcards match literally.
    pub search: String,
    /// Ordering column.
    pub sort_by: SortBy,
    /// Ordering direction.
    pub direction: Direction,
    /// Page size, already clamped to 1..=100.
    pub limit: i32,
    /// Resume after this row; `None` is the first page.
    pub after: Option<Cursor>,
}

impl ListParams {
    /// The ordering embedded in cursors (`created_at:desc`), byte-identical with Go's `SortToken`.
    #[must_use]
    pub fn sort_token(&self) -> String {
        let by = match self.sort_by {
            SortBy::CreatedAt => "created_at",
            SortBy::DueDate => "due_date",
        };
        let direction = match self.direction {
            Direction::Asc => "asc",
            Direction::Desc => "desc",
        };
        format!("{by}:{direction}")
    }

    /// Clamps the page size like Go's `Normalize` (unset → 20, above 100 → 100).
    #[must_use]
    pub fn with_clamped_limit(mut self) -> Self {
        self.limit = pagination::clamp_limit(self.limit);
        self
    }
}

/// One page. `total` is set on the first page only (`after == None`), 0 on later pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListResult {
    /// The tasks of this page.
    pub tasks: Vec<Task>,
    /// Cursor of the next page, `None` at the end.
    pub next: Option<Cursor>,
    /// Matching tasks, capped at [`MAX_COUNTED_TASKS`].
    pub total: i64,
}

/// One owner's counts. Serialised with Go's field names so both backends share the DragonflyDB entry
/// `aedst:c:tasks.stats:<user id>` (ADR-0027 section 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Stats {
    /// All tasks.
    pub total: i64,
    /// Status todo.
    pub todo: i64,
    /// Status in progress.
    pub in_progress: i64,
    /// Status done.
    pub done: i64,
    /// Not done and due in the past.
    pub overdue: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_no_due_sentinel_is_year_one() {
        assert_eq!(no_due_sort_key().year(), 1);
    }

    #[test]
    fn sort_tokens_match_go() {
        let params = ListParams {
            user_id: Uuid::nil(),
            statuses: vec![],
            priorities: vec![],
            search: String::new(),
            sort_by: SortBy::default(),
            direction: Direction::default(),
            limit: 0,
            after: None,
        };
        assert_eq!(params.sort_token(), "created_at:desc");
        assert_eq!(params.clone().with_clamped_limit().limit, 20);
        let due = ListParams { sort_by: SortBy::DueDate, direction: Direction::Asc, ..params };
        assert_eq!(due.sort_token(), "due_date:asc");
    }

    #[test]
    fn stats_serialise_with_go_field_names() {
        let json = serde_json::to_string(&Stats { total: 1, in_progress: 1, ..Stats::default() }).unwrap();
        assert_eq!(json, r#"{"Total":1,"Todo":0,"InProgress":1,"Done":0,"Overdue":0}"#);
    }
}
