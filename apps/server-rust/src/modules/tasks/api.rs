//! The tasks module's public boundary inside this process, the counterpart of
//! `internal/modules/tasks/api`. Another module, the module wiring and the transport reach tasks only
//! through this file: the service contract plus the vocabulary it speaks.

use std::future::Future;

use uuid::Uuid;

pub use super::domain::{
    Direction, ListParams, ListResult, MAX_COUNTED_TASKS, Priority, SortBy, Stats, Status, Task,
};
pub use crate::shared::errors::Error;

/// What the tasks module offers (Go's `api.Service`, read path only for now: see the parity table).
pub trait Service: Send + Sync + 'static {
    /// One of the caller's tasks; another user's task is `NotFound`.
    fn get_task(&self, user_id: Uuid, id: Uuid) -> impl Future<Output = Result<Task, Error>> + Send;

    /// One keyset page of the caller's tasks.
    fn list_tasks(&self, params: ListParams) -> impl Future<Output = Result<ListResult, Error>> + Send;

    /// The caller's counts for the dashboard.
    fn get_stats(&self, user_id: Uuid) -> impl Future<Output = Result<Stats, Error>> + Send;
}
