//! Registration and wiring of the tasks module (Go's `internal/modules/tasks/module`): the only place
//! that composes features and decorators. The stats cache is a decorator over the service, as in Go's
//! `stats_cache.go`, and shares Go's DragonflyDB entry.

use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use super::api::{self, Error, ListParams, ListResult, Stats, Task};
use super::features::core::application::service::Service;
use super::features::core::infrastructure::postgres::Repository;
use super::features::core::transport::connect::Handler;
use crate::platform::cache::Aside;
use crate::platform::modulekit::{self, Env, Module};
use crate::proto::aedst::tasks::v1::{TASKS_SERVICE_SERVICE_NAME, TasksServiceExt as _};

/// Go's `statsCacheName`: the same name means the same keys on both backends.
const STATS_CACHE_NAME: &str = "tasks.stats";
/// Go's `statsTTL`. Bounds how stale the dashboard counts are when an invalidation is lost.
const STATS_TTL: Duration = Duration::from_secs(30);

/// Every procedure of `TasksService`; the ones not ported answer `unimplemented` (see the README).
const METHODS: [&str; 8] = [
    "CreateTask",
    "GetTask",
    "ListTasks",
    "UpdateTask",
    "DeleteTask",
    "CompleteTask",
    "ReopenTask",
    "GetTaskStats",
];

/// The tasks module.
pub struct TasksModule;

impl Module for TasksModule {
    fn name(&self) -> &'static str {
        "tasks"
    }

    fn procedures(&self) -> Vec<String> {
        METHODS
            .iter()
            .map(|method| modulekit::procedure(TASKS_SERVICE_SERVICE_NAME, method))
            .collect()
    }

    fn roles(&self) -> Vec<(String, Vec<String>)> {
        vec![modulekit::any_user(TASKS_SERVICE_SERVICE_NAME)]
    }

    fn mount(&self, env: &Env, router: connectrpc::Router) -> connectrpc::Router {
        let service = Service::new(Repository::new(env.db.clone()));
        let cached = CachedStats {
            inner: service,
            stats: Aside::new(env.cache.clone(), STATS_CACHE_NAME, STATS_TTL),
        };
        Arc::new(Handler::new(cached)).register(router)
    }
}

/// `GetTaskStats` served cache-aside; every other call passes through. Writes (in Go today) invalidate
/// the shared entry.
struct CachedStats<S> {
    inner: S,
    stats: Aside<Stats>,
}

impl<S: api::Service> api::Service for CachedStats<S> {
    async fn get_task(&self, user_id: Uuid, id: Uuid) -> Result<Task, Error> {
        self.inner.get_task(user_id, id).await
    }

    async fn list_tasks(&self, params: ListParams) -> Result<ListResult, Error> {
        self.inner.list_tasks(params).await
    }

    async fn get_stats(&self, user_id: Uuid) -> Result<Stats, Error> {
        self.stats
            .get(&user_id.to_string(), || self.inner.get_stats(user_id))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_procedure_is_covered_by_the_built_in_policy() {
        let module = TasksModule;
        let policy = crate::platform::httpserver::access::AccessPolicy::build(
            &module.roles(),
            &std::collections::BTreeMap::new(),
            &module.public(),
            &module.procedures(),
        );
        assert!(policy.is_ok(), "{policy:?}");
        assert!(module.procedures().contains(&"/aedst.tasks.v1.TasksService/GetTask".to_owned()));
    }
}
