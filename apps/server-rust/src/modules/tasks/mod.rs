//! Tasks, the reference module (as in Go). Layout mirrors `internal/modules/tasks`:
//!
//! - [`domain`]: the module's shared vocabulary (task, status, priority, listing);
//! - [`api`]: the boundary other modules and the transport use;
//! - [`features`]: one directory per capability, each `application` → `infrastructure`, `transport`;
//! - [`module`]: registration and wiring (Go's `tasks/module`), the only place that composes features.
//!
//! A feature never imports another feature; what two features need lives in `domain` or `api`.

pub mod api;
pub mod domain;
pub mod features;
pub mod module;
