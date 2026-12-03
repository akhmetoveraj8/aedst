//! Cross-backend golden values (ADR-0027 section 3). Every expected value below was printed by the Go code
//! itself on 2026-11-29 (`apps/server/internal/shared/pagination` and `internal/shared/ids`, through a
//! temporary test passed to `go test -overlay`, so the Go tree was not modified). If Go changes a format,
//! regenerate these values the same way and change both sides in one commit.

use aedst_server_rust::shared::{ids, pagination::Cursor};
use time::{Date, Month, PrimitiveDateTime, Time};
use uuid::Uuid;

const ID: &str = "0190f5c8-7a1b-7c3d-8e4f-1234567890ab";

#[test]
fn page_tokens_are_byte_identical_with_go() {
    let id = Uuid::parse_str(ID).unwrap();
    let key = PrimitiveDateTime::new(
        Date::from_calendar_date(2026, Month::November, 29).unwrap(),
        Time::from_hms_micro(10, 30, 0, 123_456).unwrap(),
    )
    .assume_utc();
    let created = Cursor { sort: "created_at:desc".into(), key, id };
    assert_eq!(
        created.encode(),
        "MXxjcmVhdGVkX2F0OmRlc2N8MTc5NTk0ODIwMDEyMzQ1NnwwMTkwZjVjOC03YTFiLTdjM2QtOGU0Zi0xMjM0NTY3ODkwYWI"
    );

    let no_due = Cursor {
        sort: "due_date:asc".into(),
        key: aedst_server_rust::modules::tasks::domain::no_due_sort_key(),
        id,
    };
    assert_eq!(
        no_due.encode(),
        "MXxkdWVfZGF0ZTphc2N8LTYyMTM1NTk2ODAwMDAwMDAwfDAxOTBmNWM4LTdhMWItN2MzZC04ZTRmLTEyMzQ1Njc4OTBhYg"
    );

    // A token minted by Go decodes here to the same position.
    let decoded = Cursor::decode(&created.encode(), "created_at:desc").unwrap().unwrap();
    assert_eq!(decoded, created);
}

#[test]
fn owner_ids_are_byte_identical_with_go() {
    assert_eq!(
        ids::from_external("https://idp.example.com", "312345678901234567").to_string(),
        "e4ab95e1-2fbd-8862-a72c-baf9fe750e6b"
    );
    assert_eq!(
        ids::from_external("https://idp-a", "auth0|abc").to_string(),
        "5641f8c6-118c-8771-a887-334b54419ac8"
    );
    assert_eq!(ids::from_external("https://idp", ID).to_string(), ID);
}
