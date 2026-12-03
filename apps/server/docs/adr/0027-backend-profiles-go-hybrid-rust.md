# ADR-0027: Backend profiles: Go, Go + Rust (hybrid) or Rust

- Status: Accepted (owner decision, 2026-11-29). **Supersedes [ADR-0025](0025-rust-admission-criteria.md) for
  `apps/server-rust` only**: R1-R3 do not gate it, R5 is replaced by section 5 below, R4, R6 and R7 still hold.
  ADR-0025 keeps applying to every other new Rust component next to the Go server. ADR-0026 is unchanged: the
  gateway still asks Go who a client is.
- Scope: `apps/server` (the reference backend), `apps/server-rust` (new), deployment (Helm, Compose).
- Status of the Rust server: **EXPERIMENTAL, off by default, never compiled** (no Rust toolchain on the authoring
  machine on 2026-11-29). See `docs/content/status.md`.

## Context

The owner wants the customer of this template to choose the backend: entirely Go (fast development), Go and
Rust together, or entirely Rust (maximum performance), with the Rust backend inheriting the architecture,
technology choices, structure and code quality of the Go backend. ADR-0025 allowed Rust only for a component
that a profile proves CPU-bound and that owns no business rule or security decision; a full Rust backend
cannot meet that, so this is an explicit owner decision that replaces ADR-0025 for this one app.

The price ADR-0025 described is real and is accepted knowingly: every feature exists twice, there is a second
toolchain and CI job, and the two implementations can drift. The rest of this ADR is how the drift is kept
out of the product.

## Decision

### 1. Three deployment profiles, one product

| Profile | What serves the API | Status |
|---|---|---|
| `go` (default) | `apps/server` only | Verified (Core) |
| `hybrid` | The ingress routes the procedures listed as done in the parity table (section 4) to `apps/server-rust`, all other paths to `apps/server` | EXPERIMENTAL |
| `rust` | `apps/server-rust` only | **Not deployable yet**: blocked by section 6 (background jobs) and by parity |

The profile is deployment configuration (Helm values, Compose profile), never a client concern: every client
talks to the same Connect API and cannot tell which backend answered.

### 2. One contract, one schema, one configuration

- **API**: the Protobuf files in `apps/server/api/proto` are the only contract. Rust generates its types and
  service traits at build time (`connectrpc-build` + `buffa`, as the gateway and Desktop do); nothing generated
  is committed, nothing is hand-mirrored.
- **Schema**: the Goose migrations in `apps/server/migrations` own the database for every profile. The Rust
  server never migrates (SQLx without its `migrate` feature) and reads and writes the same tables.
- **Configuration**: the same `AEDST_*` variables with the same meaning and defaults (`AEDST_HTTP_ADDR`,
  `AEDST_DATABASE_*`, `AEDST_OIDC_*`, `AEDST_ROLE_POLICY`, `AEDST_CACHE_*`, `AEDST_SHUTDOWN_*`). A variable the Rust
  server does not support yet is listed in its README, never silently reinterpreted.

### 3. Behaviour that must be byte-identical

A request answered by either backend must be indistinguishable. These are pinned by golden tests on both sides:

- the owner id derived from a token (`ids.FromExternal`: SHA-256 of `issuer NUL subject`, UUID version 8);
- the page token format (`internal/shared/pagination`: version, sort token, microseconds, id; base64url);
- error codes and client messages (`httpserver.ToConnectError`; `NotFound` stays "task not found");
- the access policy: deny by default, the `AEDST_ROLE_POLICY` syntax, `authenticated`, `scope:<name>`, `/*`;
- LIKE escaping (`internal/shared/like`), sort defaults, page-size clamping, the 10 000 count cap.

### 4. Go is the reference; Rust follows

- **Core first still holds**: a feature is built and verified on Go + Web first. Rust implements it afterwards,
  procedure by procedure.
- `apps/server-rust/README.md` keeps the **parity table**: one row per Connect procedure (`done`, `read-only`,
  `missing`). A procedure is routed to Rust in `hybrid` only when its row is `done` and the contract tests pass
  against both servers. A Rust handler for a procedure that is not done answers `UNIMPLEMENTED`.
- **The routing unit in `hybrid` is a Connect procedure path** (`/aedst.tasks.v1.TasksService/GetTask`), so the
  hot read paths can move first. A whole service moves when all its procedures are done.

### 5. Architecture and security mirror Go

- Layout: `src/platform/*` (config, observability, database, cache, auth, httpserver, modulekit),
  `src/shared/*` (errors, ids, pagination, like), `src/modules/<name>/{domain, application (ports + service),
  infrastructure, transport, module}`. Same boundary rules as `apps/server/AGENTS.md`: another module only
  through its `api`, `platform` never imports `modules`, `domain` imports nothing but `shared`.
- The Rust server is a second **OIDC resource server** with the same settings and checks as
  `internal/platform/auth`: algorithm allow-list before any key lookup, `typ` allow-list, issuer, audience,
  required `exp`, clock skew, ID/refresh tokens refused, roles and scopes read the same way. One JWT crate
  (`jsonwebtoken`), confined to `src/platform/auth`. It issues no tokens (ADR-0019 holds).
- Validation: Rust has no protovalidate. The `buf.validate` rules of each implemented procedure are enforced in
  transport and domain and pinned by the contract tests (open item: a protovalidate implementation for Rust).
- Cache: DragonflyDB through `src/platform/cache` only, fail-open, TTL on every entry, never correctness (same
  rules as Go). Mutual exclusion stays PostgreSQL advisory locks.

### 6. Integration events and background jobs (open)

Every Go write that changes state publishes an integration event as a River job inserted in the same
transaction (ADR-0014). River supports inserting jobs from other languages (its official Python and Ruby
clients do exactly that against the same `river_job` table), so the Rust write path will insert
`platform.event_delivery` jobs in its own transaction through one `src/platform/events` module, pinned by a
contract test against the River version in `apps/server/go.mod`. **Until that module exists the Rust server
implements no write that publishes an event**; those procedures stay on Go in `hybrid`.

Working those jobs is the second half: River workers exist only in Go. In `hybrid` the Go processes work them.
For `rust` there is no decision yet; the candidates are (a) keep a Go worker Deployment (`AEDST_JOBS_QUEUES`) as
the job runner, or (b) a Rust worker over the same table, which re-implements River and is rejected unless
River publishes a Rust client. The `rust` profile is not deployable until this is decided in a follow-up ADR.

### 7. Toolchain and stack

Rust 1.100.1 (edition 2024), axum 0.8.9, Tokio 1.54.1, SQLx 0.9.1 (PostgreSQL, runtime-tokio, rustls),
connectrpc 0.9.1, PostgreSQL 19, DragonflyDB through `redis` 1.8.3. Every version verified against
crates.io / static.rust-lang.org on 2026-11-29. All three Rust projects (`apps/desktop`, `apps/gateway`,
`apps/server-rust`) pin one toolchain channel (rule T1 of `scripts/rust/check-approved-crates.mjs`).
Approved crates and rejections: [library-first/server-rust](../../../../docs/content/library-first/server-rust.md).

## Exit criteria (EXPERIMENTAL to verified)

1. One green CI run of `server-rust-ci` on GitHub: `cargo fmt --check`, `clippy --all-targets -D warnings`,
   `cargo test`, `cargo deny check`.
2. The contract test suite (golden page tokens, owner ids, error codes, access policy) passes against both
   servers on the same database.
3. A load run of the procedures moved to Rust with numbers next to the Go numbers (`task loadtest:*`), so the
   performance claim rests on measurements, not on the language.

## Consequences

- Every feature costs a second implementation; the parity table makes the gap visible instead of hiding it.
- Queries are SQLx runtime queries until the compile-time-checked macros (`query_as!` with an offline `.sqlx`
  cache, the SQLx equivalent of sqlc) can be generated against a database; that is the first follow-up once a
  toolchain is available.
- `docs/agent/rules.md`, `AGENTS.md`, `apps/server/AGENTS.md` and `docs/content/decisions/server.md` point here.

## Revisit when

The Rust parity table falls more than one release behind Go, the load run shows no gain worth the second
implementation, or River gains a Rust client (then section 6 (b) becomes possible).
