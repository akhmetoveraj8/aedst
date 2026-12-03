//! The SQL of the core read path: the same statements as `apps/server/sql/tasks/queries.sql` (sqlc), with
//! the same indexes in mind (`idx_tasks_user_created_keyset`, `idx_tasks_user_due_keyset`, the trigram
//! indexes). Differences are mechanical only: enums are read as text, and the open first-page cursor is
//! written in SQL (`COALESCE($n, 'infinity')`) because SQLx has no infinity value for `OffsetDateTime`.
//!
//! One statement per ordering, so each keeps a plain, index-friendly `ORDER BY` (a CASE-switched one cannot
//! use an index). Parameters: $1 owner, $2 statuses (text[]), $3 priorities (text[]), $4 escaped search,
//! $5 cursor key (NULL = first page), $6 cursor id, $7 limit + 1.

macro_rules! task_columns {
    () => {
        "id, user_id, title, description, status::text AS status, priority::text AS priority, \
         due_date, completed_at, created_at, updated_at, version"
    };
}

macro_rules! list_filters {
    () => {
        "user_id = $1 \
         AND (cardinality($2::text[]) = 0 OR status = ANY ($2::text[]::tasks.status[])) \
         AND (cardinality($3::text[]) = 0 OR priority = ANY ($3::text[]::tasks.priority[])) \
         AND ($4::text = '' OR title ILIKE '%' || $4 || '%' OR description ILIKE '%' || $4 || '%')"
    };
}

/// Go: `FindTaskByIDAndUserID`.
pub const FIND_BY_ID_AND_USER_ID: &str = concat!(
    "SELECT ",
    task_columns!(),
    " FROM tasks.tasks WHERE id = $1 AND user_id = $2"
);

/// Go: `ListTasksByCreatedDesc`.
pub const LIST_CREATED_DESC: &str = concat!(
    "SELECT ",
    task_columns!(),
    " FROM tasks.tasks WHERE ",
    list_filters!(),
    " AND (created_at, id) < (COALESCE($5::timestamptz, 'infinity'::timestamptz), \
       COALESCE($6::uuid, 'ffffffff-ffff-ffff-ffff-ffffffffffff'::uuid)) \
     ORDER BY created_at DESC, id DESC LIMIT $7"
);

/// Go: `ListTasksByCreatedAsc`.
pub const LIST_CREATED_ASC: &str = concat!(
    "SELECT ",
    task_columns!(),
    " FROM tasks.tasks WHERE ",
    list_filters!(),
    " AND (created_at, id) > (COALESCE($5::timestamptz, '-infinity'::timestamptz), \
       COALESCE($6::uuid, '00000000-0000-0000-0000-000000000000'::uuid)) \
     ORDER BY created_at ASC, id ASC LIMIT $7"
);

/// Go: `ListTasksByDueDesc`. Tasks without a due date sort at year 1 (`to_timestamp(-62135596800)`).
pub const LIST_DUE_DESC: &str = concat!(
    "SELECT ",
    task_columns!(),
    " FROM tasks.tasks WHERE ",
    list_filters!(),
    " AND (COALESCE(due_date, to_timestamp(-62135596800)), id) < \
       (COALESCE($5::timestamptz, 'infinity'::timestamptz), \
        COALESCE($6::uuid, 'ffffffff-ffff-ffff-ffff-ffffffffffff'::uuid)) \
     ORDER BY COALESCE(due_date, to_timestamp(-62135596800)) DESC, id DESC LIMIT $7"
);

/// Go: `ListTasksByDueAsc`.
pub const LIST_DUE_ASC: &str = concat!(
    "SELECT ",
    task_columns!(),
    " FROM tasks.tasks WHERE ",
    list_filters!(),
    " AND (COALESCE(due_date, to_timestamp(-62135596800)), id) > \
       (COALESCE($5::timestamptz, '-infinity'::timestamptz), \
        COALESCE($6::uuid, '00000000-0000-0000-0000-000000000000'::uuid)) \
     ORDER BY COALESCE(due_date, to_timestamp(-62135596800)) ASC, id ASC LIMIT $7"
);

/// Go: `CountTasks`. $5 is the cap: counting stops there ("at least").
pub const COUNT: &str = concat!(
    "SELECT count(*) FROM (SELECT 1 FROM tasks.tasks WHERE ",
    list_filters!(),
    " LIMIT $5::int) AS capped"
);

/// Go: `GetTaskStats`.
pub const STATS: &str = "SELECT \
    count(*) AS total, \
    count(*) FILTER (WHERE status = 'todo') AS todo, \
    count(*) FILTER (WHERE status = 'in_progress') AS in_progress, \
    count(*) FILTER (WHERE status = 'done') AS done, \
    count(*) FILTER (WHERE status != 'done' AND due_date IS NOT NULL AND due_date < now()) AS overdue \
    FROM tasks.tasks WHERE user_id = $1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_query_is_owner_scoped() {
        for sql in [FIND_BY_ID_AND_USER_ID, LIST_CREATED_DESC, LIST_CREATED_ASC, LIST_DUE_DESC, LIST_DUE_ASC, COUNT, STATS] {
            assert!(sql.contains("user_id = $"), "{sql}");
        }
    }

    #[test]
    fn the_due_sentinel_matches_the_domain() {
        let sentinel = format!("to_timestamp({})", crate::modules::tasks::domain::NO_DUE_UNIX_SECONDS);
        assert!(LIST_DUE_ASC.contains(&sentinel));
        assert!(LIST_DUE_DESC.contains(&sentinel));
    }
}
