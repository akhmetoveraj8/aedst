# AI review prompt: apps/gateway

Review the pull request diff under `apps/gateway/` (Rust realtime WebSocket gateway, EXPERIMENTAL and off by default). Report findings only; do not push fixes. The gateway is experimental: flag new feature work that has no spec under `apps/server/specs/realtime/`.

## Read first

1. `apps/gateway/AGENTS.md` (situational rules: authentication, envelope, limits, consumer)
2. `docs/content/library-first/gateway.md` and `apps/gateway/approved-crates.txt` (approved crates)
3. ADR-0021, ADR-0025 and ADR-0026 in `apps/server/docs/adr/` (why NATS and Rust, when backend code may be Rust, how access and the envelope work)
4. `docs/agent/conventions/gateway.md` (naming)
5. `docs/agent/status.json` (what has actually been compiled and run)

## Also check

- No token verification here: clients are authenticated only through `auth::Authenticator`, which calls the Go `RealtimeService.GetConnectionAccess`; no JWT crate, no OIDC settings, no token in a log line or an echoed subprotocol.
- The envelope, frame and subject are not changed here first: `apps/server/api/proto/aedst/events/v1/envelope.proto` is additive only and the frame fixture in `natsbridge/testdata` pins the client format.
- Generated types come from `crate::proto` (`build.rs`); no hand-written messages or Connect client; no committed generated code.
- Every socket write and network call is bounded (`WRITE_TIMEOUT`, `AEDST_GATEWAY_API_TIMEOUT_SECONDS`); nothing waits on a client inside `Hub::dispatch`; new limits live in `config.rs` with a safe default and a test.
- Errors are `thiserror` enums; no `unwrap()`, `expect()`, `panic!` outside tests; no `unsafe`; `tracing`, never `println!`.
- A new crate is registry-verified, listed in `approved-crates.txt` and the Library-First page in the same change, and keeps the version Desktop uses when both use it (`scripts/rust/check-approved-crates.sh`).
- Engineering standard (`docs/agent/quality-bar.md`): Rust edition 2024 idioms, the security and performance pages.

Post findings as a PR review with event COMMENT; never approve (approval is a human's). If nothing applies, post one short comment saying so.
