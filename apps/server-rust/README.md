# aedst-server-rust

The AEDST backend in Rust ([ADR-0027](../server/docs/adr/0027-backend-profiles-go-hybrid-rust.md)): the same
Connect API (`apps/server/api/proto`), the same PostgreSQL schema (Goose migrations of `apps/server`), the same
`AEDST_*` configuration and the same observable behaviour as the Go server in `apps/server`, which stays the
reference. **Status: EXPERIMENTAL, off by default, never compiled** (see `docs/content/status.md`).

## Profiles

| Profile | What serves the API |
|---|---|
| `go` (default) | `apps/server` only |
| `hybrid` | The ingress sends the procedures marked **done** below to this server, every other path to `apps/server` |
| `rust` | This server only. **Not deployable yet**: writes and background jobs are missing (ADR-0027 section 6) |

## Parity table (`aedst.tasks.v1.TasksService`)

A procedure may be routed here in `hybrid` only when it is **done** and the contract tests pass against both
servers. Everything else answers `unimplemented`.

| Procedure | Status | Notes |
|---|---|---|
| `GetTask` | done (unverified) | Owner-scoped, `task not found` for a foreign id |
| `ListTasks` | done (unverified) | Filters, both orderings, keyset pages with Go-compatible tokens, first-page total capped at 10 000 |
| `GetTaskStats` | done (unverified) | Cache-aside on the shared DragonflyDB entry `aedst:c:tasks.stats:<user>` (30 s) |
| `CreateTask`, `UpdateTask`, `DeleteTask`, `CompleteTask`, `ReopenTask` | missing | Publish integration events: needs `platform/events` (River job insert, ADR-0027 section 6) and idempotency keys |
| `TasksOperatorService/*` | missing | Not mounted; stays on Go |
| Every other module | missing | `notifications`, `media`, `admin`, `webhooks`, `search`, `appattest`, `integrity`, `capabilities` |

"Unverified" means written against the Go behaviour and golden-tested where that needs no compiler run; it has
not been built or run.

## Configuration

Read with the Go names and defaults: `AEDST_ENV`, `AEDST_HTTP_ADDR` (`:8080`), `AEDST_SHUTDOWN_TIMEOUT_SECONDS`
(15), `AEDST_SHUTDOWN_DRAIN_SECONDS` (0), `AEDST_DATABASE_URL`, `AEDST_DATABASE_READ_URL`,
`AEDST_DATABASE_MAX_CONNS` (20), `AEDST_DATABASE_STATEMENT_TIMEOUT_MS` (15000), `AEDST_OIDC_ISSUER`,
`AEDST_OIDC_AUDIENCE`, `AEDST_OIDC_JWKS_URL`, `AEDST_OIDC_ALGORITHMS` (`RS256,ES256,EdDSA`),
`AEDST_OIDC_TOKEN_TYPES` (`at+jwt,JWT`), `AEDST_OIDC_ROLES_CLAIM` (`roles`), `AEDST_OIDC_ROLES_ORG`,
`AEDST_OIDC_TENANT_CLAIM`, `AEDST_OIDC_TENANT_REQUIRED`, `AEDST_OIDC_CLOCK_SKEW_SECONDS` (30), `AEDST_ROLE_POLICY`,
`AEDST_CACHE_ADDR`, `AEDST_CACHE_PASSWORD`, `AEDST_CACHE_DB`, `AEDST_CACHE_ALLOW_PLAINTEXT`, `AEDST_LOG_LEVEL`,
standard `OTEL_*`, the HTTP limits `AEDST_HTTP_READ_HEADER_TIMEOUT_SECONDS` (5), `AEDST_HTTP_IDLE_TIMEOUT_SECONDS`
(120), `AEDST_REQUEST_TIMEOUT_SECONDS` (30), `AEDST_MAX_REQUEST_BYTES` (1048576), `AEDST_HTTP_MAX_HEADER_BYTES` (65536,
HTTP/1 and HTTP/2), `AEDST_MAX_IN_FLIGHT` (1024; 0 = off), and the rate limits `AEDST_TRUSTED_PROXY_HOPS` (0),
`AEDST_AUTH_RATE_LIMIT_PER_MINUTE` (30), `AEDST_AUTH_FAIL_RATE_LIMIT_PER_MINUTE` (60), `AEDST_API_RATE_LIMIT_PER_MINUTE`
(1200), `AEDST_PROCEDURE_RATE_LIMITS`. Two variables exist only here, because this server owns its accept loop and
its database admission: `AEDST_HTTP_MAX_CONNECTIONS` (10000; 0 = off) and `AEDST_DATABASE_MAX_CONCURRENCY` (twice
`AEDST_DATABASE_MAX_CONNS`; 0 = off). `AEDST_HTTP_ADDR` accepts `:port`, `host:port` (host names too) and
`[v6]:port`. In staging and production `AEDST_OIDC_JWKS_URL` must be https. A malformed value (a cache address with
a bad port, a zero timeout that would switch a protection off) fails startup with every problem listed; nothing
silently falls back to a default.

The database URLs and the cache password never reach a log: they are held in a `Secret` whose `Debug` is redacted,
so a stray `{:?}` of the whole `Config` leaks nothing.

**Not supported yet** (the Go server honours them; here they are ignored or switch a feature off): `AEDST_CACHE_TLS`
(the cache stays off, and so the rate limits are per replica), the jobs pool, `AEDST_CORS_*`,
`AEDST_HTTP_WRITE_TIMEOUT_SECONDS` (the request timeout bounds what it bounds in Go), `AEDST_DATABASE_POOLER`,
tenancy (`tenancy.ApplyFromContext`; no tenant-scoped module is ported). `AEDST_DATABASE_READ_URL` is read and the
pool is in `Env::read_db`, but no ported procedure uses it: tasks reads must see their own writes, as in Go.

## Resilience (what keeps one failure from becoming an outage)

| Failure | What happens |
|---|---|
| Identity provider down or hijacked | The discovery document must name exactly the configured issuer; in staging and production every URL must be https; only keys of the configured algorithms' families are kept, and a `kid` must match the token algorithm's family. Keys are parsed once and cached. After 15 min they are refreshed in the background while the old ones keep serving (up to 6 h; older keys are not trusted, the answer is `unavailable`). A failed fetch is not retried before an exponential, jittered backoff (1 s to 60 s), and requests that would need the network fail at once from that negative cache. One fetch at a time. An unknown key id forces one refresh per minute |
| Abusive or runaway client | Go's budgets, keys and answers, shared with Go through DragonflyDB (GCRA, `rate:` keys): public procedures per address, failed authentications per address (once spent, the address is refused before its token is read, `Retry-After: 60`), every authenticated call per user, expensive procedures per user and bucket. While DragonflyDB fails, a per-replica limiter with the same limits decides (`aedst_ratelimit_fail_open`): an outage never removes the limits and never refuses everything |
| Database saturated | At most `AEDST_DATABASE_MAX_CONCURRENCY` operations hold or wait for a connection; the next one is refused at once with `resource_exhausted` + `Retry-After: 1` instead of waiting 5 s for the pool. Each operation uses ONE connection for all its statements (the list and its count), so concurrent lists cannot deadlock the pool by each holding one connection and waiting for a second. A first page that holds every match reports its own length and skips the count |
| Overload | At `AEDST_MAX_IN_FLIGHT` concurrent requests the next ones get `resource_exhausted` + `Retry-After` at once; each request has `AEDST_REQUEST_TIMEOUT_SECONDS`; a body over `AEDST_MAX_REQUEST_BYTES` is refused unread (declared length) or cut off (streamed); connections beyond `AEDST_HTTP_MAX_CONNECTIONS` wait in the kernel backlog. Probes sit outside these limits |
| Slow or idle client | A client must send its headers within `AEDST_HTTP_READ_HEADER_TIMEOUT_SECONDS`; a header block over `AEDST_HTTP_MAX_HEADER_BYTES` is refused on HTTP/1 and HTTP/2 alike; a connection with no request for `AEDST_HTTP_IDLE_TIMEOUT_SECONDS` is closed gracefully (HTTP/2: GOAWAY), and dead HTTP/2 peers are pinged and dropped |
| Handler panic | No `panic = "abort"`: the panic hook logs message and location as JSON, the request answers `internal`, every other request and the process continue |
| Rolling deploy | SIGTERM: `/readyz` answers 503 `draining`, the server keeps serving for `AEDST_SHUTDOWN_DRAIN_SECONDS`, then the listener closes and open requests get `AEDST_SHUTDOWN_TIMEOUT_SECONDS`. Set the drain to the balancer's health-check interval times its failure threshold (a warning is logged in staging and production when it is 0) |
| Saturated database pool | `/readyz` reads an atomic updated by a checker that pings through a pool of its own; the instance leaves the balancer only after 3 consecutive failed pings, so a full API pool cannot make it flap out and push its load onto the others |
| Slow or dead DragonflyDB | Every command has 150 ms (Go's). After 5 consecutive failures the cache is skipped for 10 s, then exactly one request probes it while the others keep skipping it. A DragonflyDB that is down at startup or restarts later is reconnected on use. Concurrent misses for one key share one load; TTLs vary by 10 %; entries are written with `SET NX EX` so a value in a format this server cannot read (Go's Protobuf `p`, a `n` "not found" marker) is never overwritten |
| Runaway query | `statement_timeout` (`AEDST_DATABASE_STATEMENT_TIMEOUT_MS`) is set on every connection; PostgreSQL cancels the statement and the answer is `deadline_exceeded`. The list and count statements are planned per execution (`persistent(false)`), so a cached generic plan cannot switch their filters to a full scan |

Metrics (OTel, exported when `OTEL_EXPORTER_OTLP_ENDPOINT` is set): `aedst_rpc_requests`,
`aedst_rpc_duration_seconds`, `aedst_rpc_in_flight` (label `procedure` only takes procedures this process serves),
Go's `aedst_cache_requests`, `aedst_cache_fail_open` and `aedst_ratelimit_fail_open`, and the pool's
`aedst_db_pool_connections{pool,state}`, `aedst_db_acquire_duration_seconds` and `aedst_db_shed`. Traces continue the
caller's W3C `traceparent`; every database operation is a client span (`db.system.name`, `db.operation.name`). Every
request has an `x-request-id` (the caller's when it is short and plain, else a UUID v7) in its span, its logs and the
response.

## Known differences from Go

- The listener is hyper's auto connection builder (HTTP/1.1 and HTTP/2) driven by `src/platform/httpserver/server.rs`,
  not `axum::serve` (which cannot bound header reads or cap connections).
- Request validation: Go runs protovalidate; here the `buf.validate` rules of each implemented procedure are
  checked by hand. Same code (`invalid_argument`), possibly different message text.
- SQL: runtime SQLx queries (constants, bound parameters). The compile-time-checked `query_as!` with an offline
  `.sqlx` cache (the SQLx counterpart of sqlc) needs a database at build time; it is the first follow-up.
- The access guard is axum middleware in front of the Connect router (Go: a connect interceptor); it answers in
  the client's protocol: Connect unary JSON, a Connect streaming end-of-stream envelope, or gRPC / gRPC-Web
  trailers-only with the request's own content type. So do the timeout and load-shedding layers.
- Rate-limit and pool-saturation errors carry `Retry-After` but not yet Go's `ErrorInfo` / `RetryInfo` details.
- The listing's total is exact up to the cap like Go; an estimated count would change the API contract, so it
  belongs in Go first (Core first) and then here.

## Deployment

`deployments/docker/Dockerfile` (build context: the repository root) and `deployments/k8s/server-rust.yaml`
(Deployment, Service, PodDisruptionBudget, probes, non-root, read-only root filesystem). Both UNVERIFIED: never built
or applied. The schema comes from apps/server's migration image.

## Commands

`buf` must be on `PATH` (`build.rs` generates the API from `apps/server/api/proto`). From this directory:

```
task lint    # cargo fmt --check, cargo clippy --all-targets -- -D warnings
task test    # cargo test (the database tests in tests/postgres.rs run only with AEDST_TEST_DATABASE_URL set)
task build   # cargo build (RELEASE=1 for --release)
task deny    # cargo deny check
task run     # needs AEDST_DATABASE_URL, AEDST_OIDC_ISSUER, AEDST_OIDC_AUDIENCE and a migrated database (task migrate in apps/server)
```

Each prints `SKIPPED` when cargo is not installed.
