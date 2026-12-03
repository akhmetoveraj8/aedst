//! Feature modules (vertical slices). `all()` is the registry, the counterpart of the blank imports in
//! `apps/server/cmd/server/modules.go`: adding a module is one line here, and `main` names no module.

pub mod tasks;

use crate::platform::modulekit::Module;

/// Every module this server hosts.
#[must_use]
pub fn all() -> Vec<Box<dyn Module>> {
    vec![Box::new(tasks::module::TasksModule)]
}
