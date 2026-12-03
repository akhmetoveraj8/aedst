//! The tasks repository against a real PostgreSQL: ownership, keyset paging through every ordering, filters,
//! the first-page total, the statistics and the server-side statement timeout.
//!
//! These tests need a database that `apps/server` has migrated (`task migrate` there) and are skipped, with a
//! note on stderr, unless `AEDST_TEST_DATABASE_URL` points at one. They create rows under random owner ids and
//! delete them afterwards; they never touch other owners' rows.
//!
//! ```text
//! AEDST_TEST_DATABASE_URL=postgres://aedst:aedst@localhost:5432/aedst cargo test --test postgres
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::time::Duration;

use aedst_server_rust::modules::tasks::api::{Direction, ListParams, Priority, SortBy, Status};
use aedst_server_rust::modules::tasks::features::core::application::ports::Repository as _;
use aedst_server_rust::modules::tasks::features::core::infrastructure::postgres::Repository;
use aedst_server_rust::platform::database::{self, Database};
use aedst_server_rust::shared::errors::Kind;
use aedst_server_rust::shared::pagination::Cursor;
use sqlx::PgPool;
use time::{Duration as TimeDuration, OffsetDateTime};
use uuid::Uuid;

const TASKS_PER_OWNER: usize = 25;

#[allow(clippy::print_stderr)]
fn database_url() -> Option<String> {
    let url = std::env::var("AEDST_TEST_DATABASE_URL").ok().filter(|url| !url.is_empty());
    if url.is_none() {
        eprintln!("skipped: set AEDST_TEST_DATABASE_URL to a database migrated by apps/server");
    }
    url
}

struct Fixture {
    pool: PgPool,
    repo: Repository,
    owner: Uuid,
    other: Uuid,
}

impl Fixture {
    async fn new(url: &str) -> Self {
        let pool = database::connect_lazy(url, 8, Duration::from_secs(15)).unwrap();
        let (owner, other) = (Uuid::now_v7(), Uuid::now_v7());
        let fixture = Self { repo: Repository::new(Database::new(pool.clone(), "api", 16)), pool, owner, other };
        let now = OffsetDateTime::now_utc();
        for i in 0..TASKS_PER_OWNER {
            fixture.insert(owner, i, now).await;
        }
        for i in 0..3 {
            fixture.insert(other, i, now).await;
        }
        fixture
    }

    /// Task `i` of `owner`: statuses and priorities cycle, every third task has no due date, the title of
    /// every fifth contains `needle`, and created_at is one minute apart (distinct keys, but the due dates
    /// collide in pairs so the id tiebreaker is exercised).
    async fn insert(&self, owner: Uuid, i: usize, now: OffsetDateTime) {
        let status = ["todo", "in_progress", "done"][i % 3];
        let priority = ["low", "medium", "high", "urgent"][i % 4];
        let minutes = i64::try_from(i).unwrap();
        let created = now - TimeDuration::minutes(minutes);
        let due = (i % 3 != 0).then(|| now + TimeDuration::days(i64::try_from(i / 2).unwrap() - 5));
        let completed = (status == "done").then_some(created);
        let title = if i % 5 == 0 { format!("needle task {i}") } else { format!("task {i}") };
        sqlx::query(
            "INSERT INTO tasks.tasks (id, user_id, title, description, status, priority, due_date, completed_at, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5::tasks.status, $6::tasks.priority, $7, $8, $9, $9)",
        )
        .bind(Uuid::now_v7())
        .bind(owner)
        .bind(title)
        .bind(if i == 7 { "100% done_ish" } else { "" })
        .bind(status)
        .bind(priority)
        .bind(due)
        .bind(completed)
        .bind(created)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn cleanup(&self) {
        sqlx::query("DELETE FROM tasks.tasks WHERE user_id = ANY($1)")
            .bind(vec![self.owner, self.other])
            .execute(&self.pool)
            .await
            .unwrap();
    }

    fn params(&self, sort_by: SortBy, direction: Direction, limit: i32) -> ListParams {
        ListParams {
            user_id: self.owner,
            statuses: vec![],
            priorities: vec![],
            search: String::new(),
            sort_by,
            direction,
            limit,
            after: None,
        }
    }

    /// Walks every page and returns the ids in order, plus the first page's total.
    async fn walk(&self, mut params: ListParams) -> (Vec<Uuid>, i64) {
        let (mut ids, mut total) = (Vec::new(), 0);
        for page in 0..20 {
            let result = self.repo.list(&params).await.unwrap();
            if page == 0 {
                total = result.total;
            } else {
                assert_eq!(result.total, 0, "only the first page counts");
            }
            ids.extend(result.tasks.iter().map(|task| task.id));
            match result.next {
                Some(cursor) => params.after = Some(cursor),
                None => return (ids, total),
            }
        }
        unreachable!("paging did not end");
    }
}

#[tokio::test]
async fn every_ordering_pages_through_each_task_exactly_once() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    for sort_by in [SortBy::CreatedAt, SortBy::DueDate] {
        for direction in [Direction::Asc, Direction::Desc] {
            let (ids, total) = fixture.walk(fixture.params(sort_by, direction, 7)).await;
            let unique: HashSet<_> = ids.iter().collect();
            assert_eq!(ids.len(), TASKS_PER_OWNER, "{sort_by:?} {direction:?}");
            assert_eq!(unique.len(), TASKS_PER_OWNER, "no task twice: {sort_by:?} {direction:?}");
            assert_eq!(total, i64::try_from(TASKS_PER_OWNER).unwrap());
        }
    }
    fixture.cleanup().await;
}

#[tokio::test]
async fn created_order_is_strict_and_a_cursor_for_another_order_is_not_accepted_by_the_codec() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    let first = fixture.repo.list(&fixture.params(SortBy::CreatedAt, Direction::Desc, 10)).await.unwrap();
    assert_eq!(first.tasks.len(), 10);
    assert!(first.tasks.windows(2).all(|pair| pair[0].created_at > pair[1].created_at), "newest first");
    let cursor = first.next.unwrap();
    assert!(Cursor::decode(&cursor.encode(), "due_date:asc").is_err());
    fixture.cleanup().await;
}

#[tokio::test]
async fn filters_and_search_apply_and_the_total_follows_them() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;

    let mut done = fixture.params(SortBy::CreatedAt, Direction::Desc, 50);
    done.statuses = vec![Status::Done];
    let result = fixture.repo.list(&done).await.unwrap();
    assert!(result.tasks.iter().all(|task| task.status == Status::Done));
    assert_eq!(result.total, i64::try_from(result.tasks.len()).unwrap());

    let mut urgent_todo = fixture.params(SortBy::CreatedAt, Direction::Desc, 50);
    urgent_todo.statuses = vec![Status::Todo];
    urgent_todo.priorities = vec![Priority::Low, Priority::Urgent];
    let result = fixture.repo.list(&urgent_todo).await.unwrap();
    assert!(result.tasks.iter().all(|t| t.status == Status::Todo && matches!(t.priority, Priority::Low | Priority::Urgent)));

    let mut needle = fixture.params(SortBy::CreatedAt, Direction::Desc, 50);
    needle.search = "NEEDLE".into();
    let result = fixture.repo.list(&needle).await.unwrap();
    assert_eq!(result.tasks.len(), TASKS_PER_OWNER.div_ceil(5), "every fifth title, case-insensitive");

    let mut percent = fixture.params(SortBy::CreatedAt, Direction::Desc, 50);
    percent.search = "100%".into();
    let result = fixture.repo.list(&percent).await.unwrap();
    assert_eq!(result.tasks.len(), 1, "% is a literal, not a wildcard");
    percent.search = "%".into();
    assert_eq!(fixture.repo.list(&percent).await.unwrap().tasks.len(), 1, "a lone % matches only the task that contains one");
    fixture.cleanup().await;
}

#[tokio::test]
async fn one_owner_never_sees_another_owners_tasks() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    let mine = fixture.repo.list(&fixture.params(SortBy::CreatedAt, Direction::Desc, 100)).await.unwrap();
    let foreign = fixture
        .repo
        .list(&ListParams { user_id: fixture.other, ..fixture.params(SortBy::CreatedAt, Direction::Desc, 100) })
        .await
        .unwrap();
    assert_eq!(mine.tasks.len(), TASKS_PER_OWNER);
    assert_eq!(foreign.tasks.len(), 3);
    assert!(foreign.tasks.iter().all(|task| task.user_id == fixture.other));

    let their_id = foreign.tasks[0].id;
    assert!(fixture.repo.find_by_id_and_user_id(their_id, fixture.other).await.is_ok());
    match fixture.repo.find_by_id_and_user_id(their_id, fixture.owner).await {
        Err(error) => assert_eq!(error.kind, Kind::NotFound, "a foreign id looks like a missing one"),
        Ok(_) => panic!("a foreign task was returned"),
    }
    fixture.cleanup().await;
}

#[tokio::test]
async fn repeated_listings_keep_answering_identically() {
    // Past the fifth execution PostgreSQL may switch a prepared statement to a generic plan. The list
    // statements are not prepared (`persistent(false)`), so the tenth answer must equal the first.
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    let mut params = fixture.params(SortBy::DueDate, Direction::Asc, 10);
    params.search = "task".into();
    let first = fixture.repo.list(&params).await.unwrap();
    for _ in 0..12 {
        let again = fixture.repo.list(&params).await.unwrap();
        assert_eq!(
            again.tasks.iter().map(|t| t.id).collect::<Vec<_>>(),
            first.tasks.iter().map(|t| t.id).collect::<Vec<_>>()
        );
        assert_eq!(again.total, first.total);
    }
    fixture.cleanup().await;
}

#[tokio::test]
async fn statistics_count_per_status_and_overdue() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    let stats = fixture.repo.stats(fixture.owner).await.unwrap();
    assert_eq!(stats.total, i64::try_from(TASKS_PER_OWNER).unwrap());
    assert_eq!(stats.todo + stats.in_progress + stats.done, stats.total);
    assert!(stats.overdue >= 0 && stats.overdue <= stats.total - stats.done);
    let other = fixture.repo.stats(fixture.other).await.unwrap();
    assert_eq!(other.total, 3);
    fixture.cleanup().await;
}

#[tokio::test]
async fn a_runaway_statement_is_cut_off_by_the_server_and_classified_as_a_timeout() {
    let Some(url) = database_url() else { return };
    let pool = database::connect_lazy(&url, 2, Duration::from_millis(200)).unwrap();
    let started = std::time::Instant::now();
    let error = sqlx::query("SELECT pg_sleep(5)").execute(&pool).await.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(3), "PostgreSQL cancelled it after 200 ms");
    assert_eq!(database::wrap("test.sleep", error).kind, Kind::Timeout, "SQLSTATE 57014");
    // The connection is healthy again afterwards.
    assert!(database::ping(&pool).await);
}

#[tokio::test]
async fn twice_as_many_concurrent_lists_as_connections_all_finish_without_starving() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    // 8 connections, a gate of 16, 16 concurrent multi-page lists (each needs the page and the count). With one
    // connection per call they queue and finish; the old two-acquires-per-call shape let every call hold one
    // connection while waiting for a second, and all of them timed out together.
    let repo = std::sync::Arc::new(Repository::new(Database::new(fixture.pool.clone(), "api", 16)));
    let mut calls = tokio::task::JoinSet::new();
    for _ in 0..16 {
        let (repo, params) = (std::sync::Arc::clone(&repo), fixture.params(SortBy::CreatedAt, Direction::Desc, 5));
        calls.spawn(async move { repo.list(&params).await.map(|page| page.total) });
    }
    while let Some(outcome) = calls.join_next().await {
        assert_eq!(outcome.unwrap().unwrap(), i64::try_from(TASKS_PER_OWNER).unwrap());
    }
    fixture.cleanup().await;
}

#[tokio::test]
async fn a_single_page_reports_its_own_length_as_the_total() {
    let Some(url) = database_url() else { return };
    let fixture = Fixture::new(&url).await;
    let all = fixture.repo.list(&fixture.params(SortBy::DueDate, Direction::Asc, 100)).await.unwrap();
    assert!(all.next.is_none());
    assert_eq!(all.total, i64::try_from(TASKS_PER_OWNER).unwrap(), "no COUNT needed, same answer");
    fixture.cleanup().await;
}
