//! Rate-limit settings, with Go's names, defaults and meaning (`apps/server/internal/platform/config`):
//! per client address for public procedures and for failed authentications, per user for every authenticated
//! call, per user and procedure for the expensive ones.

use std::collections::BTreeMap;

/// `AEDST_TRUSTED_PROXY_HOPS`, the per-address and per-user budgets, and `AEDST_PROCEDURE_RATE_LIMITS`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LimitSettings {
    /// `AEDST_TRUSTED_PROXY_HOPS`, default 0: the exact number of reverse proxies in front of the server. 0 uses
    /// the socket peer; N uses the Nth address from the right of `X-Forwarded-For`. A wrong value lets clients
    /// spoof the address the per-address budgets count.
    pub trusted_proxy_hops: usize,
    /// `AEDST_AUTH_RATE_LIMIT_PER_MINUTE`, default 30: per client address, for each public procedure. 0 = off.
    pub auth_per_minute: u32,
    /// `AEDST_AUTH_FAIL_RATE_LIMIT_PER_MINUTE`, default 60: failed authentications per client address; once
    /// spent, that address is refused before its token is looked at. 0 = off.
    pub auth_fail_per_minute: u32,
    /// `AEDST_API_RATE_LIMIT_PER_MINUTE`, default 1200: per user, every authenticated call. 0 = off.
    pub api_per_minute: u32,
    /// `AEDST_PROCEDURE_RATE_LIMITS` (`/pkg.Service/Method=10,/pkg.Service/*=60`): per user, on top of the
    /// per-user budget; overlays the modules' built-in limits, `0` switches one off.
    pub procedures: BTreeMap<String, u32>,
}

/// Parses `AEDST_PROCEDURE_RATE_LIMITS` like Go's `env` tags (`,` between entries, `=` between key and value).
/// Whether a key names a served procedure is checked once the modules are mounted.
pub fn parse_procedure_limits(raw: &str, bad: &mut Vec<String>) -> BTreeMap<String, u32> {
    let mut limits = BTreeMap::new();
    for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let Some((procedure, value)) = entry.split_once('=') else {
            bad.push(format!("AEDST_PROCEDURE_RATE_LIMITS entry {entry:?} has no '='"));
            continue;
        };
        match value.trim().parse::<u32>() {
            Ok(per_minute) => {
                limits.insert(procedure.trim().to_owned(), per_minute);
            }
            Err(_) => bad.push(format!(
                "AEDST_PROCEDURE_RATE_LIMITS entry {entry:?}: {value:?} is not a non-negative integer"
            )),
        }
    }
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedure_limits_parse_like_go() {
        let mut bad = Vec::new();
        let limits = parse_procedure_limits("/a.v1.A/Get=10, /a.v1.A/*=60,/a.v1.A/Off=0", &mut bad);
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(limits.get("/a.v1.A/Get"), Some(&10));
        assert_eq!(limits.get("/a.v1.A/*"), Some(&60));
        assert_eq!(limits.get("/a.v1.A/Off"), Some(&0));
        parse_procedure_limits("/a.v1.A/Get=-1,/a.v1.A/List", &mut bad);
        assert_eq!(bad.len(), 2, "{bad:?}");
    }
}
