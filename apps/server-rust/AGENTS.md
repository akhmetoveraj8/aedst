# apps/server-rust - AI agent instructions

The full Rust backend: Rust 1.100.1, edition 2024, axum 0.8.9, Tokio 1.54.1, SQLx 0.9.1, connectrpc 0.9.1
([ADR-0027](../server/docs/adr/0027-backend-profiles-go-hybrid-rust.md)). Read the root [AGENTS.md](../../AGENTS.md),
then [`apps/server/AGENTS.md`](../server/AGENTS.md): **every rule there applies here too** (module boundaries,
owner-scoped queries, deny-by-default access, keyset pagination, cache rules, no ORM, one async mechanism).
Approved crates: [library-first/server-rust](../../docs/content/library-first/server-rust.md). Conventions:
`rustfmt` + clippy defaults ([conventions/gateway](../../docs/agent/conventions/gateway.md) applies).

**Verification status (2026-11-29): never compiled.** Written without a Rust toolchain. Say exactly that.

**Go is the reference.** A feature lands in `apps/server` + web first (Core first), then here. Update the parity
table in [README.md](README.md) in the same change as a procedure.

| When you | Use |
|---|---|
| Port a procedure | Copy Go's behaviour exactly: SQL from `apps/server/sql/<module>/queries.sql`, messages from Go's errors, validation from the `buf.validate` annotations; add the row to the parity table; never route it in `hybrid` before it is done |
| Add a module | `src/modules/<name>/{api.rs, domain.rs, features/<feature>/{application,infrastructure,transport}, module.rs}`, implement `platform::modulekit::Module`, one line in `src/modules/mod.rs::all()`, its proto file in `build.rs` `PROTOS` |
| Read the caller | `Identity::from_extensions(ctx.extensions())` in transport only; pass the user id down as an argument. Never read a user id from a request |
| Return an error | `shared::errors::Error` in domain/application/infrastructure, `httpserver::errors::to_connect_error` in transport; database errors through `platform::database::wrap` |
| Write SQL | A `const` in the feature's `infrastructure/queries.rs`, bound parameters only, every query filtered by the owner (or named `Admin*`/`Operator*` with a reason). Never `format!` into SQL |
| Page a list | `shared::pagination` (tokens are byte-identical with Go: keep `tests/golden.rs` green) |
| Cache | `platform::cache::Aside` with Go's cache name and value shape, so both backends share the entry |
| Rate-limit a procedure | Return its default from `Module::rate_limits` (Go's `RateLimits`); `AEDST_PROCEDURE_RATE_LIMITS` overlays it. Never a limiter of your own: `platform/httpserver/limits.rs` on the shared `platform::cache::RateLimiter` |
| Protect or serve HTTP | Limits, timeouts and panic isolation live in `platform/httpserver/protect.rs`, the listener in `server.rs` (never `axum::serve`: it cannot bound header reads), request id and metrics in `observe.rs`. Probes stay outside the protection stack. No `panic = "abort"`, no new `unwrap`/`expect` to "handle" a panic path |
| Call the database | Through `Env::db` (or `read_db` for lag-tolerant reads only): `let mut lease = db.acquire(OP).await?` admits the operation (or refuses it at once with `resource_exhausted` when saturated) and gives it ONE connection; run every statement of the operation on `lease.conn()`, never acquire twice (hold-and-wait), and wrap the operation in `.instrument(database::span(OP))`. `statement_timeout` is already on every connection. A statement with optional filters (`... OR $n = ''`) is `.persistent(false)`; `/readyz` never uses the API pool |
| Change a cross-backend format | Never here first. Change Go, regenerate the golden values with Go (`tests/golden.rs` says how), change both in one commit |
| Write (publish an event) | Not yet: needs `platform/events` (ADR-0027 section 6). Until then the procedure answers `unimplemented` |
| Verify a token | Only `platform::auth::OidcVerifier`; never another JWT crate, never log a token |
| Add a dependency | `add-dependency` skill: registry-verified version, `approved-crates.txt`, the Library-First page; a crate Desktop or the gateway also declares keeps their exact version requirement |
| Handle an error value | `thiserror`; no `unwrap()`/`expect()`/`panic!` outside tests, no `unsafe` (forbidden) |

## Gates (run before saying done)

1. `task -d apps/server-rust lint test deny` (`buf` on `PATH`). If cargo is missing, say that nothing was compiled.
2. `bash scripts/rust/check-approved-crates.sh` (no cargo).
3. `task check` from the repo root.
