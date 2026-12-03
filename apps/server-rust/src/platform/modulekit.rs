//! The module kit, the counterpart of `internal/platform/modulekit`: a module describes itself (name,
//! procedures, public procedures, roles) and mounts its services; `main` names no module and only walks
//! `crate::modules::all()` (Go's blank imports in `cmd/server/modules.go`).

use crate::platform::cache::Cache;
use crate::platform::database::Database;
use crate::platform::httpserver::limits::ProcedureLimit;

/// What a module gets to wire itself (Go's `modulekit.Env`).
#[derive(Clone)]
pub struct Env {
    /// The API pool behind its admission gate (requests, and everything that writes or reads its own write).
    pub db: Database,
    /// The pool for lag-tolerant reads (Go's `env.ReadPool`): `AEDST_DATABASE_READ_URL`, or the API pool itself
    /// when no replica is configured. Never read your own write through it.
    pub read_db: Database,
    /// DragonflyDB, `None` when not configured or unreachable (callers never branch on it: `Aside` loads).
    pub cache: Option<Cache>,
}

/// A vertical slice. Implemented once per module in `modules/<name>/module.rs`.
pub trait Module: Send + Sync {
    /// The module id, as in Go (`tasks`).
    fn name(&self) -> &'static str;

    /// Every procedure this module serves in this process, `/<service>/<method>`. The access policy is
    /// validated against this list at startup (Go validates against the descriptors).
    fn procedures(&self) -> Vec<String>;

    /// Procedures that need no token. Empty for almost every module.
    fn public(&self) -> Vec<String> {
        Vec::new()
    }

    /// Built-in access policy, `(procedure or /<service>/*, alternatives)`; `AEDST_ROLE_POLICY` overrides it.
    fn roles(&self) -> Vec<(String, Vec<String>)>;

    /// Built-in per-user budgets of expensive procedures, keyed by procedure or `/<service>/*` (Go's
    /// `modulekit.Module.RateLimits`); `AEDST_PROCEDURE_RATE_LIMITS` overlays them. Empty for most modules.
    fn rate_limits(&self) -> Vec<(String, ProcedureLimit)> {
        Vec::new()
    }

    /// Registers the module's services on the Connect router.
    fn mount(&self, env: &Env, router: connectrpc::Router) -> connectrpc::Router;
}

/// "Any signed-in caller" for a whole service (Go's `modulekit.AnyUser`). Ownership still lives in the
/// queries: authenticated never means "may see every row".
#[must_use]
pub fn any_user(service: &str) -> (String, Vec<String>) {
    (format!("/{service}/*"), vec!["authenticated".to_owned()])
}

/// The full procedure name of `method` on `service`.
#[must_use]
pub fn procedure(service: &str, method: &str) -> String {
    format!("/{service}/{method}")
}
