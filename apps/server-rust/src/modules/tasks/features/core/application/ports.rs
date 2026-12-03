//! What the use cases need from the outside world (Go's `ports.go`). Implemented by
//! `infrastructure::postgres::Repository`; tests implement it in memory.

use std::future::Future;

use uuid::Uuid;

use crate::modules::tasks::api::{Error, ListParams, ListResult, Stats, Task};

/// Owner-scoped task storage. Every method filters by the owner: a foreign id is `NotFound`.
pub trait Repository: Send + Sync + 'static {
    /// The task `id` if it belongs to `user_id`.
    fn find_by_id_and_user_id(&self, id: Uuid, user_id: Uuid) -> impl Future<Output = Result<Task, Error>> + Send;

    /// One keyset page (`limit + 1` rows fetched to detect a next page); the total on the first page only.
    fn list(&self, params: &ListParams) -> impl Future<Output = Result<ListResult, Error>> + Send;

    /// One owner's counts in one aggregate query.
    fn stats(&self, user_id: Uuid) -> impl Future<Output = Result<Stats, Error>> + Send;
}
