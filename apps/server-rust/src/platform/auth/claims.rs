//! Reading an access token's claims exactly as `internal/platform/auth` does (ADR-0027 section 5): roles
//! (array, Zitadel-style object, space-separated string, dotted path), scopes (`scope` and `scp`), and the
//! checks that refuse ID, refresh and logout tokens presented as access tokens.

use serde_json::{Map, Value};

/// Claims that only an OpenID Connect ID token carries (core §2): such a token is never an access token.
const ID_TOKEN_ONLY_CLAIMS: [&str; 3] = ["nonce", "at_hash", "c_hash"];
/// Keycloak's payload `typ` values of tokens that are not access tokens.
const NON_ACCESS_TYP_CLAIMS: [&str; 4] = ["id", "refresh", "offline", "logout"];

/// A bearer that is not a compact JWS (three segments) is an opaque token; this server verifies JWTs only.
#[must_use]
pub fn looks_opaque(raw: &str) -> bool {
    raw.matches('.').count() != 2
}

/// Compares JOSE `typ` values as RFC 7515 §4.1.9 prescribes: case-insensitive, optional `application/`.
#[must_use]
pub fn same_token_type(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let lower = s.trim().to_ascii_lowercase();
        lower.strip_prefix("application/").map_or(lower.clone(), str::to_owned)
    };
    !a.is_empty() && !b.is_empty() && norm(a) == norm(b)
}

/// Why a verified token is still not an access token (RFC 9068 §4), or `None` when it is one.
#[must_use]
pub fn non_access_reason(claims: &Map<String, Value>) -> Option<String> {
    if let Some(claim) = ID_TOKEN_ONLY_CLAIMS.iter().find(|c| claims.contains_key(**c)) {
        return Some(format!("token carries the ID-token claim {claim:?}, not an access token"));
    }
    match claims.get("typ") {
        Some(Value::String(typ)) if NON_ACCESS_TYP_CLAIMS.contains(&typ.to_ascii_lowercase().as_str()) => {
            Some(format!("token typ claim {typ:?} is not an access token"))
        }
        _ => None,
    }
}

/// A string claim, or empty when absent or not a string (Go's `stringField`).
#[must_use]
pub fn string_claim<'a>(claims: &'a Map<String, Value>, key: &str) -> &'a str {
    claims.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Roles from `claim`: the exact name first, then a dotted path such as `realm_access.roles`.
#[must_use]
pub fn roles(claims: &Map<String, Value>, claim: &str, org: &str) -> Vec<String> {
    if let Some(value) = claims.get(claim) {
        return roles_from_value(value, org);
    }
    if !claim.contains('.') {
        return Vec::new();
    }
    let mut parts = claim.split('.');
    let Some(mut value) = parts.next().and_then(|first| claims.get(first)) else {
        return Vec::new();
    };
    for part in parts {
        match value.as_object().and_then(|map| map.get(part)) {
            Some(next) => value = next,
            None => return Vec::new(),
        }
    }
    roles_from_value(value, org)
}

/// Flattens a roles claim. For an object keyed by role name a non-empty `org` keeps only roles granted in
/// that organisation (a role without organisation info is dropped: fail closed); object roles are sorted.
fn roles_from_value(value: &Value, org: &str) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Value::Object(map) => {
            let mut out: Vec<String> = map
                .iter()
                .filter(|(_, granted)| org.is_empty() || granted.as_object().is_some_and(|orgs| orgs.contains_key(org)))
                .map(|(role, _)| role.clone())
                .collect();
            out.sort();
            out
        }
        Value::String(text) => text.split_whitespace().map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// OAuth scopes from `scope` and `scp` (string, or array of strings that may themselves hold several),
/// sorted and deduplicated (Go's `scopesFromToken`).
#[must_use]
pub fn scopes(claims: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    for claim in ["scope", "scp"] {
        match claims.get(claim) {
            Some(Value::String(text)) => out.extend(text.split_whitespace().map(str::to_owned)),
            Some(Value::Array(items)) => {
                for item in items.iter().filter_map(Value::as_str) {
                    out.extend(item.split_whitespace().map(str::to_owned));
                }
            }
            _ => {}
        }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn token_types_compare_like_go() {
        assert!(same_token_type("at+jwt", "application/AT+JWT"));
        assert!(same_token_type("JWT", "jwt"));
        assert!(!same_token_type("at+jwt", ""));
        assert!(!same_token_type("at+jwt", "JWT"));
    }

    #[test]
    fn refuses_id_and_refresh_tokens() {
        assert!(non_access_reason(&map(json!({"nonce": "n"}))).is_some());
        assert!(non_access_reason(&map(json!({"typ": "Refresh"}))).is_some());
        assert!(non_access_reason(&map(json!({"typ": "Bearer"}))).is_none());
    }

    #[test]
    fn reads_roles_in_every_shape() {
        assert_eq!(roles(&map(json!({"roles": ["a", "b"]})), "roles", ""), ["a", "b"]);
        assert_eq!(roles(&map(json!({"roles": "a b"})), "roles", ""), ["a", "b"]);
        assert_eq!(
            roles(&map(json!({"realm_access": {"roles": ["admin"]}})), "realm_access.roles", ""),
            ["admin"]
        );
        let zitadel = map(json!({"r": {"admin": {"org1": "d"}, "support": {"org2": "d"}, "viewer": true}}));
        assert_eq!(roles(&zitadel, "r", ""), ["admin", "support", "viewer"]);
        assert_eq!(roles(&zitadel, "r", "org1"), ["admin"]);
    }

    #[test]
    fn reads_scopes_from_both_claims() {
        let claims = map(json!({"scope": "read write", "scp": ["write", "admin extra"]}));
        assert_eq!(scopes(&claims), ["admin", "extra", "read", "write"]);
    }

    #[test]
    fn opaque_tokens_are_recognised() {
        assert!(looks_opaque("abc"));
        assert!(!looks_opaque("a.b.c"));
    }
}
