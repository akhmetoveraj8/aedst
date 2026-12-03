//! Transport-agnostic domain errors, the counterpart of `internal/shared/errors`. A [`Kind`] tells the
//! transport which status to answer with (`platform::httpserver::errors`); the `message` is safe to show the
//! client; the `source` is logged, never sent.

use std::fmt;

/// Classification of a domain error. Same set and meaning as Go's `sharederrors.Kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Unclassified: answered as a generic internal error.
    Unknown,
    /// The resource does not exist or is not the caller's.
    NotFound,
    /// A unique resource already exists.
    AlreadyExists,
    /// A concurrent change won (stale version).
    Conflict,
    /// The input is invalid.
    Validation,
    /// The caller is not authenticated.
    Unauthorized,
    /// The caller may not do this.
    Forbidden,
    /// The caller is over a rate limit.
    RateLimited,
    /// The system is not in a state that allows the operation.
    FailedPrecondition,
    /// A dependency is down; retry later.
    Unavailable,
    /// A dependency did not answer in time.
    Timeout,
}

/// A domain error carrying a [`Kind`].
#[derive(Debug)]
pub struct Error {
    /// What the transport answers with.
    pub kind: Kind,
    /// The operation that failed, `"<module>.<operation>"`, for logs.
    pub op: &'static str,
    /// The client-visible message; empty means the transport's generic text.
    pub message: String,
    /// The underlying cause, logged and recorded on the span, never sent to the client.
    pub source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl Error {
    fn new(kind: Kind, op: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            op,
            message: message.into(),
            source: None,
        }
    }

    /// The resource does not exist or belongs to someone else.
    #[must_use]
    pub fn not_found(op: &'static str, message: impl Into<String>) -> Self {
        Self::new(Kind::NotFound, op, message)
    }

    /// The input is invalid.
    #[must_use]
    pub fn validation(op: &'static str, message: impl Into<String>) -> Self {
        Self::new(Kind::Validation, op, message)
    }

    /// A concurrent change won.
    #[must_use]
    pub fn conflict(op: &'static str, message: impl Into<String>) -> Self {
        Self::new(Kind::Conflict, op, message)
    }

    /// The caller or the system is over a limit; the transport answers `resource_exhausted` + `Retry-After`.
    #[must_use]
    pub fn rate_limited(op: &'static str, message: impl Into<String>) -> Self {
        Self::new(Kind::RateLimited, op, message)
    }

    /// Wraps an infrastructure error that the caller already classified (Go's `sharederrors.Wrap`; for
    /// database errors use `platform::database::wrap`, which classifies like Go's `classify`).
    #[must_use]
    pub fn wrap(
        kind: Kind,
        op: &'static str,
        source: impl Into<Box<dyn std::error::Error + Send + Sync>>,
    ) -> Self {
        Self {
            kind,
            op,
            message: String::new(),
            source: Some(source.into()),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.source {
            Some(source) if self.message.is_empty() => write!(f, "{}: {source}", self.op),
            Some(source) => write!(f, "{}: {}: {source}", self.op, self.message),
            None => write!(f, "{}: {}", self.op, self.message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

/// SQLSTATE classes that mean "retry later" or "too slow", exactly as Go's `classifySQLState`.
#[must_use]
pub fn classify_sql_state(code: &str) -> Kind {
    match code {
        "57014" | "55P03" => Kind::Timeout,
        "53300" | "57P01" | "57P02" | "57P03" => Kind::Unavailable,
        _ if code.starts_with("08") => Kind::Unavailable,
        _ => Kind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_states_match_go() {
        assert_eq!(classify_sql_state("57014"), Kind::Timeout);
        assert_eq!(classify_sql_state("55P03"), Kind::Timeout);
        assert_eq!(classify_sql_state("08006"), Kind::Unavailable);
        assert_eq!(classify_sql_state("53300"), Kind::Unavailable);
        assert_eq!(classify_sql_state("23505"), Kind::Unknown);
    }

    #[test]
    fn display_keeps_the_cause_out_of_the_message() {
        let error = Error::not_found("tasks.Get", "task not found");
        assert_eq!(error.message, "task not found");
        assert_eq!(error.to_string(), "tasks.Get: task not found");
    }
}
