//! Rate limits in front of the handlers, the counterpart of Go's `RateLimitInterceptor`,
//! `WithFailureThrottle`, `UserRateLimitInterceptor` and `ProcedureRateLimitInterceptor`: the same keys
//! (`rl:<procedure>:<ip>`, `rl:authfail:<ip>`, `rl:user:<uuid>`, `rl:proc:<bucket>:<uuid>`), budgets, messages
//! and `Retry-After` values, on the shared GCRA limiter, so a caller has one budget across both backends in
//! the `hybrid` profile. Every limiter fails over to the per-replica fallback, never to "no limit" and never
//! to an outage.
//!
//! The client address is the socket peer, or with `AEDST_TRUSTED_PROXY_HOPS` = N the Nth address from the
//! right of `X-Forwarded-For` (Go's `realclientip` RightmostTrustedCount strategy): only entries our own
//! proxies appended are believed, never `X-Real-IP` or the leftmost entry. Written here (a few lines over
//! `std::net`) because no approved crate offers this strategy for an arbitrary hop count.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::http::HeaderMap;
use uuid::Uuid;

use crate::platform::cache::{Decision, RateLimiter};
use crate::platform::config::LimitSettings;

const MINUTE: Duration = Duration::from_secs(60);
const RATE_LIMIT_MESSAGE: &str = "rate limit exceeded, try again later";
const AUTH_FAIL_MESSAGE: &str = "too many failed authentication attempts, try again later";
const PROCEDURE_MESSAGE: &str = "rate limit for this operation exceeded, try again later";

/// The per-user budget of one expensive procedure (Go's `httpserver.ProcedureLimit`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcedureLimit {
    /// Budget per user per minute; 0 switches a built-in default off.
    pub per_minute: u32,
    /// Procedures with the same bucket share one budget; `None` counts per policy key.
    pub bucket: Option<String>,
}

/// The socket peer of the connection a request came on, inserted by the accept loop.
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(
    /// The peer's socket address.
    pub SocketAddr,
);

/// A refusal: `resource_exhausted` with this message and `Retry-After` in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    /// Go's client message.
    pub message: &'static str,
    /// Seconds for `Retry-After`.
    pub retry_after: u32,
}

/// Every budget of this process.
pub struct Limits {
    limiter: RateLimiter,
    trusted_hops: usize,
    public: HashSet<String>,
    public_per_minute: u32,
    auth_fail_per_minute: u32,
    user_per_minute: u32,
    procedures: HashMap<String, ProcedureLimit>,
}

impl Limits {
    /// Merges the modules' built-in procedure limits with `AEDST_PROCEDURE_RATE_LIMITS` (an entry replaces the
    /// default for its key, 0 removes it) and fails startup like Go on a key that would protect nothing: an
    /// unknown procedure or service, or a public procedure. Keys of services this process does not mount are
    /// ignored (in `hybrid` the Go server validates them).
    ///
    /// # Errors
    /// Every problem found, one per line.
    pub fn build(
        limiter: RateLimiter,
        settings: &LimitSettings,
        defaults: &[(String, ProcedureLimit)],
        public: &[String],
        procedures: &[String],
    ) -> Result<Self, String> {
        let mut merged: BTreeMap<String, ProcedureLimit> = defaults.iter().cloned().collect();
        for (key, per_minute) in &settings.procedures {
            merged.insert(key.clone(), ProcedureLimit { per_minute: *per_minute, bucket: None });
        }
        merged.retain(|_, limit| limit.per_minute > 0);
        let services: HashSet<&str> = procedures.iter().filter_map(|p| p.rsplit_once('/').map(|(s, _)| s)).collect();
        let mut problems = Vec::new();
        merged.retain(|key, _| {
            let service = key.rsplit_once('/').map_or("", |(s, _)| s);
            if !services.contains(service) {
                if !key.starts_with('/') || service.is_empty() {
                    problems.push(format!("procedure rate limit key {key:?} is not /<service>/<method> or /<service>/*"));
                }
                return false;
            }
            if !key.ends_with("/*") && !procedures.contains(key) {
                problems.push(format!(
                    "procedure rate limit names unknown procedure {key:?} (procedures look like /aedst.tasks.v1.TasksService/ListTasks)"
                ));
            } else if public.contains(key) {
                problems.push(format!(
                    "procedure rate limit names public procedure {key:?}: it has no authenticated caller to count"
                ));
            }
            true
        });
        if !problems.is_empty() {
            return Err(problems.join("\n"));
        }
        Ok(Self {
            limiter,
            trusted_hops: settings.trusted_proxy_hops,
            public: public.iter().cloned().collect(),
            public_per_minute: settings.auth_per_minute,
            auth_fail_per_minute: settings.auth_fail_per_minute,
            user_per_minute: settings.api_per_minute,
            procedures: merged.into_iter().collect(),
        })
    }

    /// The caller's address for the per-address budgets.
    #[must_use]
    pub fn client_ip(&self, headers: &HeaderMap, peer: Option<PeerAddr>) -> String {
        forwarded_client(headers, self.trusted_hops)
            .or_else(|| peer.map(|p| p.0.ip()))
            .map_or_else(String::new, |ip| ip.to_string())
    }

    /// A public procedure: one unit of `rl:<procedure>:<ip>` (Go's `RateLimitInterceptor`).
    pub async fn check_public(&self, procedure: &str, ip: &str) -> Option<Refusal> {
        if self.public_per_minute == 0 || !self.public.contains(procedure) {
            return None;
        }
        let decision = self.limiter.allow(&format!("rl:{procedure}:{ip}"), self.public_per_minute, MINUTE).await;
        refuse(decision, RATE_LIMIT_MESSAGE, 1)
    }

    /// Refuses an address that has spent its failed-authentication budget, before its token is looked at.
    pub async fn refuse_failed_auth(&self, ip: &str) -> Option<Refusal> {
        if self.auth_fail_per_minute == 0 {
            return None;
        }
        let decision = self.limiter.has_capacity(&format!("rl:authfail:{ip}"), self.auth_fail_per_minute, MINUTE).await;
        refuse(decision, AUTH_FAIL_MESSAGE, 60)
    }

    /// Spends one unit of the address's failed-authentication budget (a missing or refused token).
    pub async fn record_failed_auth(&self, ip: &str) {
        if self.auth_fail_per_minute > 0 {
            self.limiter.allow(&format!("rl:authfail:{ip}"), self.auth_fail_per_minute, MINUTE).await;
        }
    }

    /// An authenticated call: the per-user budget, then the procedure's own budget if it has one.
    pub async fn check_user(&self, procedure: &str, user: Uuid) -> Option<Refusal> {
        if self.user_per_minute > 0 {
            let decision = self.limiter.allow(&format!("rl:user:{user}"), self.user_per_minute, MINUTE).await;
            if let Some(refusal) = refuse(decision, RATE_LIMIT_MESSAGE, 1) {
                return Some(refusal);
            }
        }
        let (limit, bucket) = self.procedure_limit(procedure)?;
        let decision = self.limiter.allow(&format!("rl:proc:{bucket}:{user}"), limit, MINUTE).await;
        // The budget refills evenly: one unit is back after 60/N seconds.
        refuse(decision, PROCEDURE_MESSAGE, (59 + limit) / limit)
    }

    /// The limit of `procedure` (an exact key wins over `/<service>/*`) and its counter name.
    fn procedure_limit(&self, procedure: &str) -> Option<(u32, &str)> {
        let (key, limit) = match self.procedures.get_key_value(procedure) {
            Some(found) => found,
            None => {
                let (service, _) = procedure.rsplit_once('/')?;
                self.procedures.get_key_value(format!("{service}/*").as_str())?
            }
        };
        Some((limit.per_minute, limit.bucket.as_deref().unwrap_or(key)))
    }
}

fn refuse(decision: Decision, message: &'static str, retry_after: u32) -> Option<Refusal> {
    (!decision.allowed).then_some(Refusal { message, retry_after })
}

/// The `hops`-th address from the right of every `X-Forwarded-For` value together; `None` with no trusted
/// proxy, too few entries, or an entry that is not an address.
fn forwarded_client(headers: &HeaderMap, hops: usize) -> Option<IpAddr> {
    if hops == 0 {
        return None;
    }
    let entries: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .collect();
    let entry = entries.len().checked_sub(hops).and_then(|i| entries.get(i))?;
    entry
        .parse::<IpAddr>()
        .ok()
        .or_else(|| entry.parse::<SocketAddr>().ok().map(|s| s.ip()))
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const LIST: &str = "/aedst.tasks.v1.TasksService/ListTasks";
    const GET: &str = "/aedst.tasks.v1.TasksService/GetTask";
    const PING: &str = "/aedst.public.v1.PublicService/Ping";

    fn settings(procedures: &[(&str, u32)]) -> LimitSettings {
        LimitSettings {
            trusted_proxy_hops: 1,
            auth_per_minute: 2,
            auth_fail_per_minute: 2,
            api_per_minute: 100,
            procedures: procedures.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
        }
    }

    fn limits(procedures: &[(&str, u32)]) -> Result<Limits, String> {
        let defaults = vec![(LIST.to_owned(), ProcedureLimit { per_minute: 1, bucket: None })];
        let served = vec![LIST.to_owned(), GET.to_owned(), PING.to_owned()];
        Limits::build(RateLimiter::new(None), &settings(procedures), &defaults, &[PING.to_owned()], &served)
    }

    #[test]
    fn configuration_overlays_defaults_and_bad_keys_fail_startup() {
        let limits = limits(&[("/aedst.tasks.v1.TasksService/*", 5)]).unwrap();
        assert_eq!(limits.procedure_limit(LIST), Some((1, LIST)), "an exact key wins");
        assert_eq!(limits.procedure_limit(GET), Some((5, "/aedst.tasks.v1.TasksService/*")));
        assert!(self::limits(&[(LIST, 0)]).unwrap().procedure_limit(LIST).is_none(), "0 removes a default");
        assert!(self::limits(&[("/aedst.tasks.v1.TasksService/Nope", 1)]).is_err());
        assert!(self::limits(&[(PING, 1)]).is_err(), "a public procedure has no user to count");
        assert!(self::limits(&[("/aedst.other.v1.Other/*", 1)]).is_ok(), "another backend's service is ignored");
    }

    #[test]
    fn the_client_address_is_the_trusted_hop_from_the_right() {
        let limits = limits(&[]).unwrap();
        let peer = Some(PeerAddr("10.0.0.9:5000".parse().unwrap()));
        let mut headers = HeaderMap::new();
        headers.append("x-forwarded-for", HeaderValue::from_static("6.6.6.6, 203.0.113.7"));
        assert_eq!(limits.client_ip(&headers, peer), "203.0.113.7", "the leftmost (client-written) entry is ignored");
        assert_eq!(limits.client_ip(&HeaderMap::new(), peer), "10.0.0.9", "no header: the peer");
        let mut junk = HeaderMap::new();
        junk.append("x-forwarded-for", HeaderValue::from_static("not-an-ip"));
        assert_eq!(limits.client_ip(&junk, peer), "10.0.0.9");
    }

    #[tokio::test]
    async fn budgets_refuse_with_go_messages_and_retry_after() {
        let limits = limits(&[]).unwrap();
        assert!(limits.check_public(PING, "1.2.3.4").await.is_none());
        assert!(limits.check_public(PING, "1.2.3.4").await.is_none());
        let refused = limits.check_public(PING, "1.2.3.4").await;
        assert_eq!(refused, Some(Refusal { message: RATE_LIMIT_MESSAGE, retry_after: 1 }));
        assert!(limits.check_public(GET, "1.2.3.4").await.is_none(), "only public procedures count per address");

        assert!(limits.refuse_failed_auth("5.5.5.5").await.is_none());
        limits.record_failed_auth("5.5.5.5").await;
        limits.record_failed_auth("5.5.5.5").await;
        assert_eq!(limits.refuse_failed_auth("5.5.5.5").await.map(|r| r.retry_after), Some(60));

        let user = Uuid::nil();
        assert!(limits.check_user(LIST, user).await.is_none());
        let refused = limits.check_user(LIST, user).await;
        assert_eq!(refused, Some(Refusal { message: PROCEDURE_MESSAGE, retry_after: 60 }));
        assert!(limits.check_user(GET, user).await.is_none(), "GetTask has no procedure budget");
    }
}
