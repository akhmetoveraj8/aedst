//! Authentication and access policy in front of every RPC, the counterpart of Go's `AuthInterceptor` and
//! `RoleInterceptor` (ADR-0027 sections 3 and 5). Same order and the same answers:
//!
//! 1. a public procedure spends one unit of its per-address budget and passes;
//! 2. an address that spent its failed-authentication budget → `resource_exhausted` + `Retry-After: 60`;
//! 3. no bearer → `unauthenticated` "missing bearer token"; a refused token → `unauthenticated` "invalid or
//!    expired token" (both spend one unit of the address's failure budget); the IdP unreachable →
//!    `unavailable` "authentication temporarily unavailable" + `Retry-After` (spends nothing: not the caller's fault);
//! 4. a procedure with no policy → `permission_denied` "procedure has no access policy" (deny by default);
//! 5. no alternative satisfied → `permission_denied` "insufficient role" (or "insufficient role or scope");
//! 6. the per-user budget, then the procedure's own per-user budget → `resource_exhausted` + `Retry-After`.
//!
//! Policy syntax as `AEDST_ROLE_POLICY`: an alternative is `role`, `scope:<name>`, `authenticated` or a
//! `+`-joined combination; a key is a full procedure or `/<service>/*` (an exact key wins).
//!
//! Rate limiting lives in [`super::limits`]; this file only calls it in Go's order.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::middleware::Next;
use axum::response::Response;
use connectrpc::{ConnectError, ErrorCode};

use super::errors::error_response;
use super::limits::{Limits, PeerAddr, Refusal};
use crate::platform::auth::{self, Identity, OidcVerifier, VerifyError};

const AUTHENTICATED: &str = "authenticated";
const SCOPE_PREFIX: &str = "scope:";
const RETRY_AFTER_SECONDS: u32 = 5;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Alternative {
    roles: Vec<String>,
    scopes: Vec<String>,
}

impl Alternative {
    fn parse(spec: &str) -> Result<Self, String> {
        let mut alt = Self::default();
        for term in spec.split('+').map(str::trim) {
            if term.is_empty() {
                return Err(format!("{spec:?} has an empty requirement (write role, scope:name or role+scope:name)"));
            }
            if term.contains([' ', '\t']) {
                return Err(format!("{spec:?}: a role or scope name cannot contain spaces"));
            }
            match term.strip_prefix(SCOPE_PREFIX) {
                Some("") => return Err(format!("{spec:?} names no scope after {SCOPE_PREFIX:?}")),
                Some(scope) => alt.scopes.push(scope.to_owned()),
                None if term == AUTHENTICATED => {}
                None => alt.roles.push(term.to_owned()),
            }
        }
        Ok(alt)
    }

    fn allows(&self, identity: &Identity) -> bool {
        self.roles.iter().all(|r| identity.has_role(r)) && self.scopes.iter().all(|s| identity.has_scope(s))
    }
}

/// The compiled policy of the procedures this process serves.
#[derive(Debug, Default)]
pub struct AccessPolicy {
    public: HashSet<String>,
    /// Rules of one procedure, keyed `/<service>/<method>`.
    rules: HashMap<String, Vec<Alternative>>,
    /// Rules of a whole service, keyed `/<service>` (written `/<service>/*`). Kept apart from `rules` so that
    /// a lookup per request needs no allocation to build the `/<service>/*` key.
    service_rules: HashMap<String, Vec<Alternative>>,
}

impl AccessPolicy {
    /// Compiles the modules' built-in policy plus `AEDST_ROLE_POLICY` overrides, and fails startup like Go
    /// when a mounted procedure is neither public nor covered, or an override names an unknown or public
    /// procedure. Overrides for services this process does not mount are ignored: in the `hybrid` profile
    /// the Go server serves (and validates) them.
    ///
    /// # Errors
    /// Every problem found, one per line.
    pub fn build(
        builtin: &[(String, Vec<String>)],
        overrides: &BTreeMap<String, Vec<String>>,
        public: &[String],
        procedures: &[String],
    ) -> Result<Self, String> {
        let mut problems = Vec::new();
        let services: HashSet<&str> = procedures.iter().filter_map(|p| service_of(p)).collect();
        let mut policy = Self {
            public: public.iter().cloned().collect(),
            rules: HashMap::new(),
            service_rules: HashMap::new(),
        };
        let mut add = |key: &str, specs: &[String], problems: &mut Vec<String>| {
            let alternatives: Result<Vec<_>, _> = specs.iter().map(|s| Alternative::parse(s)).collect();
            let alts = match alternatives {
                Ok(alts) => alts,
                Err(error) => {
                    problems.push(format!("access policy for {key:?}: {error}"));
                    Vec::new() // listed but unusable: deny, never open
                }
            };
            match key.strip_suffix("/*") {
                Some(service) => policy.service_rules.insert(service.to_owned(), alts),
                None => policy.rules.insert(key.to_owned(), alts),
            };
        };
        for (key, specs) in builtin {
            add(key.as_str(), specs.as_slice(), &mut problems);
        }
        for (key, specs) in overrides {
            let Some(service) = service_of(key) else {
                problems.push(format!("AEDST_ROLE_POLICY key {key:?} is not /<service>/<method> or /<service>/*"));
                continue;
            };
            if !services.contains(service) {
                continue;
            }
            if !key.ends_with("/*") && !procedures.contains(key) {
                problems.push(format!("AEDST_ROLE_POLICY names an unknown procedure {key:?}"));
            } else if public.contains(key) {
                problems.push(format!("AEDST_ROLE_POLICY names the public procedure {key:?}"));
            } else {
                add(key.as_str(), specs.as_slice(), &mut problems);
            }
        }
        for procedure in procedures {
            if !policy.public.contains(procedure) && policy.required(procedure).is_none() {
                problems.push(format!("{procedure} is neither public nor covered by an access policy"));
            }
        }
        if problems.is_empty() {
            Ok(policy)
        } else {
            Err(problems.join("\n"))
        }
    }

    /// The alternatives that admit a caller to `procedure`: its own rule, else its service's. The result
    /// borrows the policy only, so a caller may hold it across an await while the request moves on.
    fn required(&self, procedure: &str) -> Option<&[Alternative]> {
        if let Some(alts) = self.rules.get(procedure) {
            return Some(alts);
        }
        let service = service_of(procedure)?;
        self.service_rules.get(service).map(Vec::as_slice)
    }
}

/// `/<service>/<method>` → `/<service>`.
fn service_of(procedure: &str) -> Option<&str> {
    let i = procedure.rfind('/').filter(|i| *i > 0)?;
    procedure.starts_with('/').then(|| &procedure[..i])
}

/// State of the guard middleware.
pub struct Guard {
    /// The compiled policy.
    pub policy: AccessPolicy,
    /// The token verifier.
    pub verifier: Arc<OidcVerifier>,
    /// The rate limits.
    pub limits: Limits,
}

/// The axum middleware in front of the Connect router. On success the caller's [`Identity`] is in the
/// request extensions (the dispatcher forwards them to `RequestContext::extensions()`).
pub async fn guard(State(guard): State<Arc<Guard>>, mut request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<PeerAddr>().copied();
    let ip = guard.limits.client_ip(request.headers(), peer);
    let content_type = request.headers().get(CONTENT_TYPE).cloned();
    let deny = |code: ErrorCode, message: &str, retry: Option<u32>| {
        error_response(content_type.as_ref(), &ConnectError::new(code, message), retry)
    };
    let limited = |refusal: Refusal| deny(ErrorCode::ResourceExhausted, refusal.message, Some(refusal.retry_after));
    // Nothing borrowed from `request` (whose body is not `Sync`) may live across an await: the path is
    // copied out (one small allocation) and the header values cloned (a reference count).
    let path = request.uri().path().to_owned();
    if guard.policy.public.contains(&path) {
        if let Some(refusal) = guard.limits.check_public(&path, &ip).await {
            return limited(refusal);
        }
        return next.run(request).await;
    }
    if let Some(refusal) = guard.limits.refuse_failed_auth(&ip).await {
        return limited(refusal);
    }
    let required = guard.policy.required(&path);
    let authorization = request.headers().get(AUTHORIZATION).cloned();
    let Some(token) = authorization.as_ref().and_then(auth::bearer_from_value) else {
        guard.limits.record_failed_auth(&ip).await;
        return deny(ErrorCode::Unauthenticated, "missing bearer token", None);
    };
    let identity = match guard.verifier.verify(token).await {
        Ok(identity) => identity,
        Err(VerifyError::Unavailable(reason)) => {
            tracing::warn!(%reason, "auth: identity provider unavailable");
            return deny(ErrorCode::Unavailable, "authentication temporarily unavailable", Some(RETRY_AFTER_SECONDS));
        }
        Err(error) => {
            tracing::debug!(%error, "auth: token rejected");
            guard.limits.record_failed_auth(&ip).await;
            return deny(ErrorCode::Unauthenticated, "invalid or expired token", None);
        }
    };
    let Some(required) = required else {
        return deny(ErrorCode::PermissionDenied, "procedure has no access policy", None);
    };
    if !required.iter().any(|alt| alt.allows(&identity)) {
        let needs_scope = required.iter().any(|alt| !alt.scopes.is_empty());
        let message = if needs_scope { "insufficient role or scope" } else { "insufficient role" };
        return deny(ErrorCode::PermissionDenied, message, None);
    }
    if let Some(refusal) = guard.limits.check_user(&path, identity.user_id).await {
        return limited(refusal);
    }
    request.extensions_mut().insert(identity);
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const GET: &str = "/aedst.tasks.v1.TasksService/GetTask";
    const DELETE: &str = "/aedst.tasks.v1.TasksService/DeleteTask";

    fn identity(roles: &[&str], scopes: &[&str]) -> Identity {
        Identity {
            user_id: uuid::Uuid::nil(),
            session_id: None,
            roles: roles.iter().map(|r| (*r).to_owned()).collect(),
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
            issuer: String::new(),
            subject: String::new(),
            tenant_id: String::new(),
            expires_at: 0,
        }
    }

    fn policy(overrides: &[(&str, &[&str])]) -> Result<AccessPolicy, String> {
        let builtin = vec![("/aedst.tasks.v1.TasksService/*".to_owned(), vec![AUTHENTICATED.to_owned()])];
        let overrides = overrides
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.iter().map(|s| (*s).to_owned()).collect()))
            .collect();
        AccessPolicy::build(&builtin, &overrides, &[], &[GET.to_owned(), DELETE.to_owned()])
    }

    #[test]
    fn an_exact_override_wins_over_the_service_rule() {
        let policy = policy(&[(DELETE, &["admin", "support+scope:tasks.delete"])]).unwrap();
        let get = policy.required(GET).unwrap();
        assert!(get.iter().any(|a| a.allows(&identity(&[], &[]))));
        let delete = policy.required(DELETE).unwrap();
        assert!(!delete.iter().any(|a| a.allows(&identity(&["support"], &[]))));
        assert!(delete.iter().any(|a| a.allows(&identity(&["support"], &["tasks.delete"]))));
        assert!(delete.iter().any(|a| a.allows(&identity(&["admin"], &[]))));
    }

    #[test]
    fn startup_fails_on_an_unknown_procedure_but_ignores_other_services() {
        assert!(policy(&[("/aedst.tasks.v1.TasksService/Nope", &["admin"])]).is_err());
        assert!(policy(&[("/aedst.notifications.v1.NotificationsService/*", &["admin"])]).is_ok());
        assert!(policy(&[(DELETE, &["admin+"])]).is_err());
    }

    #[test]
    fn a_service_rule_covers_its_methods_and_an_exact_rule_wins() {
        let policy = policy(&[]).unwrap();
        assert!(policy.required(GET).is_some(), "/service/* covers the method");
        assert!(policy.required("/aedst.tasks.v1.TasksService/Anything").is_some());
        assert!(policy.required("/aedst.other.v1.OtherService/Get").is_none(), "another service has no rule");
        assert!(policy.required("/no-method").is_none());
        assert!(policy.required("").is_none());
    }

    #[test]
    fn an_uncovered_procedure_fails_startup() {
        let error = AccessPolicy::build(&[], &BTreeMap::new(), &[], &[GET.to_owned()]).unwrap_err();
        assert!(error.contains("neither public nor covered"), "{error}");
    }
}
