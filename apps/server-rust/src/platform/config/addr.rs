//! Network addresses from the environment: the cache address (`AEDST_CACHE_ADDR`, port optional) and the listen
//! address (`AEDST_HTTP_ADDR`, port required, host name allowed). Both are strict: a typo is a startup error,
//! never a silent fall back to a default.

/// The default RESP port of DragonflyDB.
pub const DEFAULT_CACHE_PORT: u16 = 6379;

/// Splits `host`, `host:port`, `[v6]` or `[v6]:port` into the host and the optional port text.
fn split(addr: &str) -> Result<(&str, Option<&str>), String> {
    if let Some(rest) = addr.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').ok_or("has an unclosed '['")?;
        return match tail {
            "" => Ok((host, None)),
            _ => Ok((host, Some(tail.strip_prefix(':').ok_or("has text after ']' that is not ':port'")?))),
        };
    }
    match addr.split_once(':') {
        None => Ok((addr, None)),
        Some((_, rest)) if rest.contains(':') => Err("is an IPv6 address without brackets (write [::1]:6379)".into()),
        Some((host, port)) => Ok((host, Some(port))),
    }
}

/// Splits `AEDST_CACHE_ADDR` (`host`, `host:port`, `[v6]` or `[v6]:port`) into host and port. A bad port is an
/// error, never silently the default: a typo must not point the cache at another instance.
///
/// # Errors
/// The address is empty, the port is not a number in `1..=65535`, or an IPv6 host has no brackets.
pub fn split_host_port(addr: &str) -> Result<(String, u16), String> {
    let addr = addr.trim();
    if addr.is_empty() {
        return Err("is empty".into());
    }
    let (host, port) = split(addr)?;
    let port = match port {
        None => DEFAULT_CACHE_PORT,
        Some(raw) => raw
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .ok_or_else(|| format!("has the port {raw:?}, which is not a number from 1 to 65535"))?,
    };
    let host = if host.is_empty() { "localhost" } else { host };
    Ok((host.to_owned(), port))
}

/// Validates `AEDST_HTTP_ADDR` and returns what the listener binds: `:8080` (Go's form, every interface) becomes
/// `0.0.0.0:8080`; `localhost:8080`, `10.0.0.5:8080` and `[::]:8080` are kept as written and resolved at bind
/// time, so a host name works as it does in Go. Port 0 (an ephemeral port) is allowed, as in Go.
///
/// # Errors
/// No port, a port that is not a number up to 65535, an empty host in brackets or an IPv6 host without brackets.
pub fn listen_addr(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let addr = if raw.starts_with(':') { format!("0.0.0.0{raw}") } else { raw.to_owned() };
    let (host, port) = split(&addr)?;
    let Some(port) = port else {
        return Err("has no port (write host:port or :port)".into());
    };
    if port.parse::<u16>().is_err() {
        return Err(format!("has the port {port:?}, which is not a number from 0 to 65535"));
    }
    if host.is_empty() {
        return Err("has an empty host".into());
    }
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_addresses_accept_go_forms_and_host_names() {
        assert_eq!(listen_addr(":8080").as_deref(), Ok("0.0.0.0:8080"));
        assert_eq!(listen_addr("localhost:8080").as_deref(), Ok("localhost:8080"));
        assert_eq!(listen_addr("[::]:8080").as_deref(), Ok("[::]:8080"));
        assert_eq!(listen_addr("127.0.0.1:0").as_deref(), Ok("127.0.0.1:0"));
        for bad in ["", "localhost", "host:http", "host:70000", "::1:8080", "[]:8080", "[::1"] {
            assert!(listen_addr(bad).is_err(), "{bad:?} must be refused");
        }
    }
}
