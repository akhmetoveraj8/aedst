//! Authentication, the counterpart of `internal/platform/auth`. This is the only place a token is verified
//! (ADR-0027 section 5); modules read the caller with [`Identity::from_extensions`] and never see a token.
//! The server issues no tokens (ADR-0019).

pub mod claims;
pub mod oidc;

pub use oidc::{OidcVerifier, VerifyError};

use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, HeaderValue};
use uuid::Uuid;

/// The authenticated caller, placed on the request by the access guard (`platform::httpserver::access`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// The stable owner id modules key their data by (`ids::from_external(issuer, subject)`).
    pub user_id: Uuid,
    /// The IdP session (`sid`), when the token carries one.
    pub session_id: Option<Uuid>,
    /// Roles from the configured roles claim.
    pub roles: Vec<String>,
    /// OAuth scopes (`scope` / `scp`).
    pub scopes: Vec<String>,
    /// The token's issuer.
    pub issuer: String,
    /// The token's subject as issued.
    pub subject: String,
    /// The tenant from the configured tenant claim; empty in a single-tenant deployment.
    pub tenant_id: String,
    /// The token's `exp`, seconds since the Unix epoch.
    pub expires_at: u64,
}

impl Identity {
    /// Whether the caller holds `role`.
    #[must_use]
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }

    /// Whether the token was granted `scope`.
    #[must_use]
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }

    /// The caller of the current RPC. The access guard puts it into the request extensions, and the
    /// Connect dispatcher forwards those into `RequestContext::extensions()`.
    #[must_use]
    pub fn from_extensions(extensions: &axum::http::Extensions) -> Option<&Self> {
        extensions.get::<Self>()
    }
}

/// The token of an `Authorization: Bearer <token>` header (scheme case-insensitive), like Go's
/// `bearerToken`. `None` when absent, malformed or empty.
#[must_use]
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    bearer_from_value(headers.get(AUTHORIZATION)?)
}

/// [`bearer_token`] for an `Authorization` header value already taken out of the request (the access guard
/// clones the value, a reference count, so the token can outlive the borrow of the request).
#[must_use]
pub fn bearer_from_value(value: &HeaderValue) -> Option<&str> {
    let value = value.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn reads_the_bearer_like_go() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer_token(&headers), None);
        headers.insert(AUTHORIZATION, HeaderValue::from_static("bearer  abc.def.ghi "));
        assert_eq!(bearer_token(&headers), Some("abc.def.ghi"));
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer_token(&headers), None);
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer "));
        assert_eq!(bearer_token(&headers), None);
    }
}
