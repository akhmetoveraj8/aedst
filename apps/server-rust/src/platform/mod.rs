//! Cross-cutting infrastructure, the counterpart of `apps/server/internal/platform`. Modules depend on
//! platform, never the reverse: nothing under `platform` imports `crate::modules`.

pub mod auth;
pub mod cache;
pub mod config;
pub mod database;
pub mod httpserver;
pub mod modulekit;
pub mod observability;
