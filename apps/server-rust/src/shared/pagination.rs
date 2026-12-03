//! Keyset pagination, the counterpart of `internal/shared/pagination`. The page token is byte-identical with
//! Go's (ADR-0027 section 3): in the `hybrid` profile page 1 may come from one backend and page 2 from the
//! other, so a token minted by either must be accepted by both.
//!
//! Token: base64url without padding of `1|<sort>|<unix microseconds>|<uuid>`.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

/// Page size when the client asks for none.
pub const DEFAULT_LIMIT: i32 = 20;
/// Largest page a client may ask for; larger requests are clamped.
pub const MAX_LIMIT: i32 = 100;

const CURSOR_VERSION: &str = "1";

/// The position to resume after: the ordering it was minted for, the sort key of the last row returned
/// (microsecond precision, like `timestamptz`) and its id as tiebreaker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    /// The ordering, e.g. `created_at:desc`; a token is rejected under another ordering.
    pub sort: String,
    /// Sort key of the last row returned.
    pub key: OffsetDateTime,
    /// Id of the last row returned.
    pub id: Uuid,
}

/// Why a page token was refused. The transport answers every variant with `invalid page_token`.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CursorError {
    /// Not base64url, not UTF-8, or a field does not parse.
    #[error("pagination: malformed cursor")]
    Malformed,
    /// Wrong number of fields or an unknown version.
    #[error("pagination: unsupported cursor")]
    Unsupported,
    /// Minted for a different ordering.
    #[error("pagination: cursor was issued for a different sort order")]
    WrongSort,
}

impl Cursor {
    /// The opaque token returned to clients.
    #[must_use]
    pub fn encode(&self) -> String {
        let micros = self.key.unix_timestamp_nanos() / 1_000;
        let raw = format!(
            "{CURSOR_VERSION}|{}|{micros}|{}",
            self.sort,
            self.id.hyphenated()
        );
        URL_SAFE_NO_PAD.encode(raw)
    }

    /// Parses a token produced by [`Cursor::encode`] (or by Go). An empty token is the first page.
    ///
    /// # Errors
    /// [`CursorError`] for a token that is not ours or was minted for another ordering.
    pub fn decode(token: &str, want_sort: &str) -> Result<Option<Self>, CursorError> {
        if token.is_empty() {
            return Ok(None);
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(token)
            .map_err(|_| CursorError::Malformed)?;
        let raw = String::from_utf8(bytes).map_err(|_| CursorError::Malformed)?;
        let parts: Vec<&str> = raw.split('|').collect();
        let [version, sort, micros, id] = parts.as_slice() else {
            return Err(CursorError::Unsupported);
        };
        if *version != CURSOR_VERSION {
            return Err(CursorError::Unsupported);
        }
        if *sort != want_sort {
            return Err(CursorError::WrongSort);
        }
        let micros: i64 = micros.parse().map_err(|_| CursorError::Malformed)?;
        let key = OffsetDateTime::from_unix_timestamp_nanos(i128::from(micros) * 1_000)
            .map_err(|_| CursorError::Malformed)?;
        let id = Uuid::parse_str(id).map_err(|_| CursorError::Malformed)?;
        Ok(Some(Self {
            sort: (*sort).to_owned(),
            key,
            id,
        }))
    }
}

/// Normalises a client page size: unset or negative is [`DEFAULT_LIMIT`], above [`MAX_LIMIT`] is clamped.
#[must_use]
pub fn clamp_limit(limit: i32) -> i32 {
    if limit <= 0 {
        DEFAULT_LIMIT
    } else {
        limit.min(MAX_LIMIT)
    }
}

/// One page plus the cursor for the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    /// The rows of this page.
    pub items: Vec<T>,
    /// `None` when there is no next page.
    pub next: Option<Cursor>,
}

/// Turns the `limit + 1` rows a keyset query fetched into a [`Page`]: the extra row only proves that a next
/// page exists and is dropped; the next cursor comes from the last row kept.
#[must_use]
pub fn new_page<T>(mut rows: Vec<T>, limit: usize, cursor_of: impl Fn(&T) -> Cursor) -> Page<T> {
    if rows.len() <= limit {
        return Page {
            items: rows,
            next: None,
        };
    }
    rows.truncate(limit);
    let next = rows.last().map(cursor_of);
    Page { items: rows, next }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_like_go() {
        assert_eq!(clamp_limit(0), 20);
        assert_eq!(clamp_limit(-5), 20);
        assert_eq!(clamp_limit(7), 7);
        assert_eq!(clamp_limit(500), 100);
    }

    #[test]
    fn round_trips_and_rejects_another_ordering() {
        let cursor = Cursor {
            sort: "due_date:asc".into(),
            key: OffsetDateTime::UNIX_EPOCH,
            id: Uuid::nil(),
        };
        let token = cursor.encode();
        assert_eq!(Cursor::decode(&token, "due_date:asc"), Ok(Some(cursor)));
        assert_eq!(
            Cursor::decode(&token, "created_at:desc"),
            Err(CursorError::WrongSort)
        );
        assert_eq!(Cursor::decode("", "x"), Ok(None));
        assert_eq!(
            Cursor::decode("not base64!", "x"),
            Err(CursorError::Malformed)
        );
    }

    #[test]
    fn new_page_drops_the_probe_row() {
        let cursor_of = |n: &u8| Cursor {
            sort: "s".into(),
            key: OffsetDateTime::UNIX_EPOCH,
            id: Uuid::from_bytes([*n; 16]),
        };
        let page = new_page(vec![1u8, 2, 3], 2, cursor_of);
        assert_eq!(page.items, vec![1, 2]);
        assert_eq!(page.next.map(|c| c.id), Some(Uuid::from_bytes([2; 16])));
        assert!(new_page(vec![1u8, 2], 2, cursor_of).next.is_none());
    }
}
