//! The core repository on PostgreSQL (Go's `features/core/infrastructure/postgres`, read path). Every
//! statement is a constant from `queries.rs` with bound parameters; nothing is formatted into SQL.

use time::OffsetDateTime;
use tracing::Instrument as _;
use uuid::Uuid;

use super::queries;
use crate::modules::tasks::api::{Direction, Error, ListParams, ListResult, Priority, SortBy, Stats, Status, Task};
use crate::modules::tasks::domain::{self, MAX_COUNTED_TASKS, NOT_FOUND_MESSAGE};
use crate::modules::tasks::features::core::application::ports;
use crate::platform::database::{self, Database};
use crate::shared::errors::Kind;
use crate::shared::like;
use crate::shared::pagination::{self, Cursor};

#[derive(sqlx::FromRow)]
struct TaskRow {
    id: Uuid,
    user_id: Uuid,
    title: String,
    description: String,
    status: String,
    priority: String,
    due_date: Option<OffsetDateTime>,
    completed_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    version: i32,
}

impl TaskRow {
    /// A value outside the enums would mean the schema and this code disagree: an internal error.
    fn into_task(self, op: &'static str) -> Result<Task, Error> {
        let status = Status::parse(&self.status)
            .ok_or_else(|| Error::wrap(Kind::Unknown, op, format!("unknown status {:?}", self.status)))?;
        let priority = Priority::parse(&self.priority)
            .ok_or_else(|| Error::wrap(Kind::Unknown, op, format!("unknown priority {:?}", self.priority)))?;
        Ok(Task {
            id: self.id,
            user_id: self.user_id,
            title: self.title,
            description: self.description,
            status,
            priority,
            due_date: self.due_date,
            completed_at: self.completed_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
            version: self.version,
        })
    }
}

#[derive(sqlx::FromRow)]
struct StatsRow {
    total: i64,
    todo: i64,
    in_progress: i64,
    done: i64,
    overdue: i64,
}

/// The repository over the API pool (behind its admission gate, see `platform::database`).
pub struct Repository {
    db: Database,
}

impl Repository {
    /// A repository over `db`.
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

impl ports::Repository for Repository {
    async fn find_by_id_and_user_id(&self, id: Uuid, user_id: Uuid) -> Result<Task, Error> {
        const OP: &str = "tasks.FindByIDAndUserID";
        async {
            let mut lease = self.db.acquire(OP).await?;
            let row = sqlx::query_as::<_, TaskRow>(queries::FIND_BY_ID_AND_USER_ID)
                .bind(id)
                .bind(user_id)
                .fetch_optional(lease.conn())
                .await
                .map_err(|e| database::wrap(OP, e))?;
            row.ok_or_else(|| Error::not_found(OP, NOT_FOUND_MESSAGE))?.into_task(OP)
        }
        .instrument(database::span(OP))
        .await
    }

    async fn list(&self, params: &ListParams) -> Result<ListResult, Error> {
        const OP: &str = "tasks.List";
        async {
            let sql = match (params.sort_by, params.direction) {
                (SortBy::CreatedAt, Direction::Desc) => queries::LIST_CREATED_DESC,
                (SortBy::CreatedAt, Direction::Asc) => queries::LIST_CREATED_ASC,
                (SortBy::DueDate, Direction::Desc) => queries::LIST_DUE_DESC,
                (SortBy::DueDate, Direction::Asc) => queries::LIST_DUE_ASC,
            };
            // Filters go to SQL as text[] and are cast there (an enum array cannot be bound directly).
            let statuses: Vec<&str> = params.statuses.iter().map(|s| s.as_str()).collect();
            let priorities: Vec<&str> = params.priorities.iter().map(|p| p.as_str()).collect();
            let search = like::escape(&params.search);
            let limit = usize::try_from(params.limit).unwrap_or(20);

            // `persistent(false)`: these statements are planned with the actual parameters on every execution
            // (the unnamed statement). Their filters are `cardinality($2) = 0 OR ...` and `$4 = '' OR ILIKE ...`;
            // a cached generic plan, which PostgreSQL may switch to after five runs, cannot fold those away and
            // can stop using the trigram and keyset indexes. Planning costs microseconds, a wrong plan seconds.
            //
            // One connection for both statements, one after the other: two concurrent acquires per call would let
            // `pool size` concurrent lists each hold one connection while waiting for a second, until all of them
            // time out together (hold-and-wait).
            let mut lease = self.db.acquire(OP).await?;
            let rows = sqlx::query_as::<_, TaskRow>(sql)
                .persistent(false)
                .bind(params.user_id)
                .bind(statuses.as_slice())
                .bind(priorities.as_slice())
                .bind(search.as_str())
                .bind(params.after.as_ref().map(|c| c.key))
                .bind(params.after.as_ref().map(|c| c.id))
                .bind(i64::from(params.limit) + 1)
                .fetch_all(lease.conn())
                .await
                .map_err(|e| database::wrap(OP, e))?;

            // The total is reported on the first page only. When that page already holds every match (the probe
            // row of `limit + 1` did not come back), the page length IS the total: the capped COUNT, a second
            // scan with the same ILIKE filters, runs only when there is more than one page.
            let total = match (params.after.is_some(), rows.len() <= limit) {
                (true, _) => 0,
                (false, true) => i64::try_from(rows.len()).unwrap_or(i64::MAX),
                (false, false) => {
                    let (count,): (i64,) = sqlx::query_as(queries::COUNT)
                        .persistent(false)
                        .bind(params.user_id)
                        .bind(statuses.as_slice())
                        .bind(priorities.as_slice())
                        .bind(search.as_str())
                        .bind(i32::try_from(MAX_COUNTED_TASKS).unwrap_or(i32::MAX))
                        .fetch_one(lease.conn())
                        .await
                        .map_err(|e| database::wrap("tasks.List.count", e))?;
                    count
                }
            };
            drop(lease);
            let tasks = rows.into_iter().map(|row| row.into_task(OP)).collect::<Result<Vec<_>, _>>()?;

            let sort = params.sort_token();
            let by_due = params.sort_by == SortBy::DueDate;
            let page = pagination::new_page(tasks, limit, |task: &Task| Cursor {
                sort: sort.clone(),
                key: if by_due {
                    task.due_date.unwrap_or_else(domain::no_due_sort_key)
                } else {
                    task.created_at
                },
                id: task.id,
            });

            Ok::<_, Error>(ListResult {
                tasks: page.items,
                next: page.next,
                total,
            })
        }
        .instrument(database::span(OP))
        .await
    }

    async fn stats(&self, user_id: Uuid) -> Result<Stats, Error> {
        const OP: &str = "tasks.Stats";
        async {
            let mut lease = self.db.acquire(OP).await?;
            let row = sqlx::query_as::<_, StatsRow>(queries::STATS)
                .bind(user_id)
                .fetch_one(lease.conn())
                .await
                .map_err(|e| database::wrap(OP, e))?;
            Ok::<_, Error>(Stats {
                total: row.total,
                todo: row.todo,
                in_progress: row.in_progress,
                done: row.done,
                overdue: row.overdue,
            })
        }
        .instrument(database::span(OP))
        .await
    }
}
