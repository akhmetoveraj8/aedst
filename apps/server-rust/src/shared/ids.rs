//! Owner ids, the counterpart of `internal/shared/ids`. Byte-identical with Go (ADR-0027 section 3): the
//! same token must map to the same owner id whichever backend answers, or a user would see different data.

use sha2::{Digest, Sha256};
use uuid::Uuid;

/// The stable owner id for an external identity: the subject itself when it is a UUID, otherwise the first
/// 16 bytes of SHA-256(`issuer` NUL `subject`) stamped as a version-8, RFC 9562 variant UUID. Mirrors Go's
/// `ids.FromExternal`.
#[must_use]
pub fn from_external(issuer: &str, subject: &str) -> Uuid {
    if let Ok(id) = Uuid::parse_str(subject) {
        return id;
    }
    let mut hasher = Sha256::new();
    hasher.update(issuer.as_bytes());
    hasher.update([0u8]);
    hasher.update(subject.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80; // version 8
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122/9562 variant
    Uuid::from_bytes(bytes)
}

/// Parses a client-supplied id. Go's `ids.Parse` accepts the canonical hyphenated form; so does this.
///
/// # Errors
/// The input is not a UUID.
pub fn parse(value: &str) -> Result<Uuid, uuid::Error> {
    Uuid::parse_str(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Produced by the Go code itself (ids.FromExternal) on 2026-11-29; see tests/golden.rs for how.
    #[test]
    fn matches_go_for_non_uuid_subjects() {
        assert_eq!(
            from_external("https://idp.example.com", "312345678901234567").to_string(),
            "e4ab95e1-2fbd-8862-a72c-baf9fe750e6b"
        );
        assert_eq!(
            from_external("https://idp-a", "auth0|abc").to_string(),
            "5641f8c6-118c-8771-a887-334b54419ac8"
        );
    }

    #[test]
    fn a_uuid_subject_is_used_as_is() {
        let subject = "0190f5c8-7a1b-7c3d-8e4f-1234567890ab";
        assert_eq!(from_external("https://idp", subject).to_string(), subject);
    }

    #[test]
    fn the_issuer_is_part_of_the_id() {
        assert_ne!(
            from_external("https://idp-a", "auth0|abc"),
            from_external("https://idp-b", "auth0|abc")
        );
    }
}
