//! The core use cases (Go's `features/core/application/service.go`, read path). They hold no SQL and no
//! proto: input arrives as domain values, output leaves as domain values.

use uuid::Uuid;

use super::ports::Repository;
use crate::modules::tasks::api::{self, Error, ListParams, ListResult, Stats, Task};

/// The core service over a repository.
pub struct Service<R> {
    repo: R,
}

impl<R: Repository> Service<R> {
    /// A service over `repo`.
    pub fn new(repo: R) -> Self {
        Self { repo }
    }
}

impl<R: Repository> api::Service for Service<R> {
    async fn get_task(&self, user_id: Uuid, id: Uuid) -> Result<Task, Error> {
        self.repo.find_by_id_and_user_id(id, user_id).await
    }

    async fn list_tasks(&self, params: ListParams) -> Result<ListResult, Error> {
        let params = params.with_clamped_limit();
        self.repo.list(&params).await
    }

    async fn get_stats(&self, user_id: Uuid) -> Result<Stats, Error> {
        self.repo.stats(user_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::tasks::api::{Direction, Service as _, SortBy};
    use crate::modules::tasks::domain::NOT_FOUND_MESSAGE;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        seen_limit: Mutex<Option<i32>>,
    }

    impl Repository for Recorder {
        async fn find_by_id_and_user_id(&self, _id: Uuid, _user_id: Uuid) -> Result<Task, Error> {
            Err(Error::not_found("tasks.FindByIDAndUserID", NOT_FOUND_MESSAGE))
        }

        async fn list(&self, params: &ListParams) -> Result<ListResult, Error> {
            *self.seen_limit.lock().unwrap() = Some(params.limit);
            Ok(ListResult { tasks: vec![], next: None, total: 0 })
        }

        async fn stats(&self, _user_id: Uuid) -> Result<Stats, Error> {
            Ok(Stats::default())
        }
    }

    fn params(limit: i32) -> ListParams {
        ListParams {
            user_id: Uuid::nil(),
            statuses: vec![],
            priorities: vec![],
            search: String::new(),
            sort_by: SortBy::CreatedAt,
            direction: Direction::Desc,
            limit,
            after: None,
        }
    }

    #[tokio::test]
    async fn list_clamps_the_page_size_before_the_repository() {
        let service = Service::new(Recorder::default());
        service.list_tasks(params(0)).await.unwrap();
        assert_eq!(*service.repo.seen_limit.lock().unwrap(), Some(20));
        service.list_tasks(params(100)).await.unwrap();
        assert_eq!(*service.repo.seen_limit.lock().unwrap(), Some(100));
    }

    #[tokio::test]
    async fn a_foreign_task_is_not_found() {
        let service = Service::new(Recorder::default());
        let error = service.get_task(Uuid::nil(), Uuid::nil()).await.unwrap_err();
        assert_eq!(error.message, NOT_FOUND_MESSAGE);
    }
}
