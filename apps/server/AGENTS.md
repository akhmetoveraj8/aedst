# apps/server — AI agent instructions

Read the root [AGENTS.md](../../AGENTS.md) and [CONVENTIONS.md](../../CONVENTIONS.md) first —
this file only adds what's specific to the Go server.

## Before writing a spec-worthy change

A new feature, a new event, or a new command that mutates state should have
a spec under `specs/<module>/<feature>.md` (copy `specs/_template.md`)
**before** implementation — see `.claude/skills/write-spec` if present, or
just fill the template by hand. A one-line bug fix doesn't need one.

## Module boundary rules (enforced, not just documented)

- A module (`internal/modules/<name>/`) is layered
  `domain → application (ports.go + service.go) → infrastructure`, and `transport → api → application`.
  `domain` depends on nothing but stdlib and `internal/shared/**`.
- A module with more than one capability is split into **features**
  (`internal/modules/<name>/features/<feature>/{application,domain,infrastructure,transport}`; reference: `tasks`
  with `core`, `completion`, `reminders`, `operator`; rules: `docs/content/architecture/modules-and-features.md`).
  A feature holds only those four layer directories. It imports the module's shared packages (`api/`, `domain/`,
  a shared `infrastructure/<pkg>` or `transport/<pkg>`) under the same layer rules, never another feature;
  shared packages import no feature; only `<name>/module` imports features and composes them; nothing outside
  the module imports a feature. What two features both need moves to a shared package or becomes a port wired
  in `module/` (`corepg.WithReminders`). Enforced by `architecturetest/features_test.go`. Add one with
  `task new:feature -- MODULE=<name> NAME=<feature>`, then wire it in `<name>/module` (the gate fails until you do).
  A feature is not a deployable unit: contract, schema, sqlc package and registration stay with the module.
- Another module is only ever reached through its `api/` package. Direct
  imports of another module's `domain`/`application`/`infrastructure`/`transport`
  are a build-breaking violation — enforced by both `.golangci.yml`'s
  `depguard` rules and `architecturetest/boundaries_test.go` (`task arch`).
- `internal/platform/**` never imports `internal/modules/**` — modules depend
  on platform, never the reverse.
- `transport` imports only its own `api/` (plus `platform` and `shared`), never `application` or `domain`; `api/` re-exports the vocabulary transport needs. `cmd/**` imports a module only through `internal/modules/<name>/module`. No module calls another module's `*Tx` api method (`architecturetest/txcalls_test.go`): a cross-module transaction exists only inside an operator command (see "Operator (admin) mutations").
- Every library/boundary rule is a gate with a negative self-test; the table is in `docs/content/library-first/server.md` ("Enforcement"). Time comes from `sharedtime.Clock`, SQL only from sqlc (no string literals in `Exec`/`Query`), new direct dependencies go in `architecturetest/approved_modules.txt` together with the Library-First page.
- Banned dependencies (enforced by `architecturetest` and depguard): Kafka clients, RabbitMQ or any
  other broker (Redpanda is Deferred in `docs/content/decisions/server.md`; the ban stays until its trigger holds and the owner adopts it), NATS outside `internal/platform/natsbridge` (ADR-0021), RedSync/Redlock or any distributed lock in DragonflyDB, competing
  JWT libraries, ORMs. Only `internal/platform/cache` imports the go-redis RESP client (DragonflyDB has no native Go client), only `internal/platform/search` the Meilisearch client and only `internal/platform/flags` OpenFeature/flagd.

## When a change touches state and another system cares

There is exactly one asynchronous mechanism: **River** (ADR-0014). An integration
event is a River job inserted **in the same transaction** as the state change:
call `events.Publish(ctx, publisher, tx, partitionKey, payload)`
(`internal/platform/events`) inside the repository's `database.WithTx`. The payload
type declares its own event type and version (`events.Payload`: `EventType()` and
`EventVersion()` next to the struct in `modules/<producer>/api/events.go`), so a payload
cannot be published under the wrong name; a raw `Publisher.Publish` in a module fails
`architecturetest/publish_test.go`. It inserts one `platform.event_delivery` job per subscribed consumer with
`InsertManyTx` on your `tx` (`river_job` is the outbox: no outbox/inbox table,
relay or in-process bus exists). Never publish outside the transaction, never
from a request handler on its own, and do not add Kafka or RabbitMQ. NATS JetStream
exists for one purpose (ADR-0021): `internal/platform/natsbridge` forwards allowlisted
event types (`AEDST_NATS_FORWARD_TYPES`) to the Rust realtime gateway (`apps/gateway`)
as a River-delivered consumer (no dual write, the event id is the `Nats-Msg-Id`); only
that package imports the NATS client, and Go consumers still use River. The body is the Protobuf
`aedst.events.v1.EventEnvelope` (ADR-0026); a new backend component in Rust needs the criteria of ADR-0025 (the full Rust backend `apps/server-rust` is ADR-0027: this Go server stays the reference, a feature lands here first). Deferred or scheduled work of a module's
own is a plain River job of its own kind (`internal/platform/jobs`). See
`internal/modules/tasks/features/completion/infrastructure/postgres/postgres.go`'s `Complete`
method for the reference implementation.

A producing module's whole wiring is its `Setup` hook (`internal/modules/<name>/module`):
the publisher is `env.Self().Publisher()` there (its own database's when it has one),
passed to the repository as its `EventWriter`. Every `Publish` mints a **new** event id: the
`(consumer, event_id)` unique key of a delivery does not catch a retried command. A
transition that publishes an event must therefore be **guarded in SQL**
(`UPDATE … WHERE status <> 'done' RETURNING …`; no row → return the current
state, publish nothing) or run behind `platform/idempotency`, otherwise a retry publishes a
second event and every consumer receives a second delivery. The only shared messaging table left is
`platform.idempotency_keys` (ADR-0012): never create per-module copies.
Domain and application code never import `platform/events` (enforced by
`architecturetest`): publish from `infrastructure/postgres`, subscribe from
`infrastructure/events`.

## When a change reacts to another module's event

Copy `internal/modules/notifications`: declare the module's consumers ONCE, in one
`events.Bindings[deps]` table in `infrastructure/events` (`{EventType: ..., Consumer: "<module>.<consumer>", Handle: ...}`);
its `Consumes()` (the table's `Subscriptions()`) is the module's `Consumes:` and its `Subscribe`
registers the same table, so the static catalog other processes use cannot drift from the
handlers (`architecturetest/consumes_test.go` forbids a hand-written `[]modulekit.Consume` and a
direct `registry.Subscribe`; startup fails on an undeclared hosted consumer,
`Plan.VerifySubscriptions`). Import the
publisher **only through its `api/` package** (the event type and payload struct
live in `modules/<producer>/api/events.go`), and make the handler **idempotent**:
delivery is at-least-once (River retries with backoff, then discards; there is no
inbox table). Key the effect on the event id (`UNIQUE source_event_id`) or use a
version-guarded upsert, run it in one transaction on the **jobs pool**, and store
your own projection in your own schema. Consumer names are stored in job args:
never rename one. Events only gain fields within a version; a breaking change is
a new `…v2` event published beside the old one. The event must carry what the
consumer needs — never call back into the producer. Test with
`internal/platform/events/eventstest` (real River client) or
`Registry.Dispatch` (synchronous, for replays and unit tests).

## When you add a list that can grow

Keyset pagination, never `OFFSET` (`internal/shared/pagination`; reference:
`modules/tasks` `ListTasks*` queries and `modules/notifications` `List`): order by
`created_at DESC, id DESC` with the cursor `(created_at, id) < ($after_created_at, $after_id)`,
fetch `limit+1`, index `(owner_id, created_at DESC, id DESC)`: the owner (and tenant) equality
prefix first, then the keyset columns all in the one direction the query orders by (a mixed
`(created_at DESC, id)` cannot serve it; the module template's index is exactly this). No
`count(*)` on the paging path. Filters that are
Go string types go to SQL as `text[]` and are cast there (pgx cannot encode
enum arrays). Substring search uses `pg_trgm` indexes; escape LIKE
metacharacters. Indexes on existing tables are created `CONCURRENTLY` in a
`-- +goose no transaction` migration, each preceded by `DROP INDEX CONCURRENTLY IF EXISTS` of the
same name in the same file: a failed concurrent build leaves an INVALID index that `IF NOT EXISTS`
would keep. The migration Job and `task migrate` finish with `scripts/check-invalid-indexes`, which
fails on any `NOT indisvalid` index.

## Adding or wiring a module

`cmd/server` names no module. A module registers itself from
`internal/modules/<name>/module` (`modulekit.Register`: `Name`, `Requires`, `Setup`,
`Mount`, `Retention`, `Files`, `Public`, `Roles`, `Config`, `Features`, `Consumes`) and gets
**one blank-import line** in `cmd/server/modules.go`. Other modules' services arrive through
`modulekit.Require[api.X]` (never an import of their `application`). `architecturetest` fails
when a module directory has no registration or is not imported there. Details:
`docs/content/server/architecture.md` ("Module registry").

Every hook receives an `Env` that **belongs to the module** (`cmd/server` hands each one
`env.For(name)`). A module reaches its data only through `env.Self()`: `Pool()` (requests,
writes, read-your-writes), `JobsPool()` (River handlers, consumers, retention), `ReadPool()`
(lag-tolerant reads: its own database, else `AEDST_DATABASE_READ_URL`, else the primary),
`Jobs()` and `Publisher()` (its own database's River client when `AEDST_DATABASE_URL_<MODULE>`
is set). There are no shared pool fields on `Env` and no lookup by module name, so a typo or
another module's name cannot compile; the few names that are still strings (`SharesDatabaseWith`,
`AEDST_DATABASE_URL_<MODULE>`, `For`) panic or fail startup on an unregistered unit.

A module's configuration is its own: a `Config` struct with `caarlos0/env` tags in
`<name>/module/config.go`, declared as `Config: &Config{}` and read with
`modulekit.ConfigOf[Config](env)`. `cmd/server` parses and validates every module's config at
startup (`LoadModuleConfigs`; a `Validate(config.Env) error` method runs there), never in
`internal/platform/config`. Client sub-capabilities derived from it go in the `Features` hook
(`"attest.play_integrity"`). Add every variable to `.env.example` and the Helm chart and run
`task docs:config`; `internal/platform/config/documented_test.go` reads the module structs
(`config/envdoc`) and fails when one is missing.

## Connection pools

Two pools: `api` (requests; event `InsertTx` rides its transactions) and `jobs` (River, event consumers), plus an optional `read` pool (`AEDST_DATABASE_READ_URL`, lag-tolerant reads only).
Code that runs in a background worker or an event subscriber must use the jobs
pool; request handlers use the api pool. Keep
`replicas × (MAX_CONNS + JOBS_MAX_CONNS)` under Postgres `max_connections`.
With `AEDST_DATABASE_POOLER=pgbouncer` the api pool is forced to pgx CacheDescribe and startup requires `AEDST_DATABASE_DIRECT_DSN` or `AEDST_JOBS_POLL_ONLY=true`; session-scoped features (`lock.Locker`, LISTEN/NOTIFY) only take a `database.DirectPool`, never the api pool. See `docs/content/server/scaling.md`.

## When you need mutual exclusion

Use PostgreSQL advisory locks via `internal/platform/lock` (`TryXact` inside a
transaction is preferred; `Locker` for session locks). Never a DragonflyDB
lock. For leader-only periodic work, River's own leader election/unique jobs.

## When you need cache or rate limiting

DragonflyDB through `internal/platform/cache` (`RateLimiter`, `Aside`). When DragonflyDB is unreachable the
`RateLimiter` answers from an in-process per-replica token bucket (`golang.org/x/time/rate`, at most 200k keys)
and returns the decision together with the error: log the error and honour the decision. A limiter outage
degrades to per-replica limits, never to no limit and never to an outage (`aedst_ratelimit_fail_open` counts
fallback decisions). Never put correctness (locks, dedup, queues) in DragonflyDB.

### When you need cache

Cache only a read that is hot, tolerates staleness and has an obvious invalidation; measure first
(`aedst_db_slow_queries`, traces). Then use the one helper, never go-redis directly:

```go
stats := cache.NewAside[api.Stats](env.Cache, "tasks.stats", 30*time.Second) // name = "<module>.<what>"
v, err := stats.Get(ctx, userID.String(), func(ctx context.Context) (api.Stats, error) { return load(ctx) })
_ = stats.Invalidate(ctx, userID.String()) // in the write path, after the write returned
```

- Reference: `internal/modules/tasks/module/stats_cache.go` (`GetTaskStats`): the read and every invalidating
  write sit in one decorator over `api.Service`, composed in `<module>/module` because two features write.
  A single-feature cache is a port in `application` with the adapter in `infrastructure`.
- Every entry has a TTL and the loader is the truth: `env.Cache` may be nil and DragonflyDB may be down, the
  helper then just loads (fail open). Never branch on whether the cache exists, never fail a write on it.
- Invalidate explicitly after the write (`Invalidate(keys...)`, or `GetTagged` + `InvalidateTag` for a group of
  entries such as one owner's pages). Choose the TTL as the staleness you accept when an invalidation is lost
  or a read races a write; say in a comment what the TTL bounds.
- Never cache an authorization decision or anything per-token longer than the token lives; never cache what a
  transaction is about to decide on. Keys carry the owner id when the value is per owner.
- Values are Protobuf (generated messages) or JSON (anything else), at most 1 MiB; concurrent misses share one
  load (`singleflight`); `WithNegative` caches "not found" only where that is asked often.
- Metrics: `aedst_cache_requests{cache,result}` and `aedst_cache_fail_open{cache,op}`. Tests:
  `internal/platform/cache/cachetest` (in-process store, no container).

## When you need search or a feature flag

Search: `env.Search` (`internal/platform/search`, Meilisearch). PostgreSQL stays the
source of truth and `pg_trgm` serves simple lookups; use the engine only for ranked,
typo-tolerant search. Never write to it from a request: register a `Source` for your
index on `env.SearchSources` in `Setup` and call `env.Indexer.EnqueueTx(ctx, tx, index, id)`
inside the write's transaction (a River job reloads the row and upserts or deletes).
It is optional, so fall back to `pg_trgm` when `env.Search` is `search.Disabled`.

Flags: `env.Flags.Bool(ctx, key, default, targetingKey)` (`internal/platform/flags`,
OpenFeature + flagd). The default is what runs when flagd is down, so it must be the
safe behaviour. Flags gate rollout only: never authorisation, limits that protect data,
or correctness. Definitions live in Helm `flagd.flags`.

## Authentication

Handlers never verify tokens: `httpserver.AuthInterceptor` does, through
`platformauth.Verifier` (the OIDC resource-server verifier, ADR-0017 and
ADR-0019). Read the caller with `platformauth.FromContext`. The server has no
`auth` module and issues no tokens: do not add a second token format, password
hashing or session storage, and do not verify JWTs anywhere else, in Go or in Rust: the realtime gateway (`apps/gateway`) asks
`RealtimeService.GetConnectionAccess` (`internal/platform/realtime`, ADR-0026) who a client is; identity
features (sign-in, MFA, recovery, the user directory) belong in the IdP.

## When data belongs to an organisation (tenants)

Single-tenant is the default. A tenant-scoped module is stamped with
`task new:module -- NAME=<id> TENANT=1` (ADR-0024): a `tenant_id` column, `ENABLE` + `FORCE ROW
LEVEL SECURITY` with a policy on `platform.current_tenant_id()`, and every query in a transaction
that calls `tenancy.ApplyFromContext` first (tenant from the token, `AEDST_OIDC_TENANT_CLAIM`).
`architecturetest/tenancy_test.go` fails on a `tenant_id` table without RLS or a module that never
applies the scope. The server connects as a role without SUPERUSER/BYPASSRLS (`aedst_app` in
Compose, `deployments/docker/postgres-init`); migrations run as the owner.

## Observability

OpenTelemetry only (`internal/platform/observability`): use `otel.Tracer`/
`otel.Meter` and `slog` with the request context (trace_id is added
automatically). Do not add Prometheus-specific instrumentation, per-vendor
SDKs or a second logger.

## Migrations

Every SQL change needs a goose migration that passes `task lint:migrations`
(squawk). Use `-- +goose NO TRANSACTION` for `CREATE INDEX CONCURRENTLY`.
Run `task gen` after touching `sql/` or `api/proto/`.

Create it with `goose -dir migrations/<module> create <what> sql`: a **timestamp version**
(`20261129120000_<what>.sql`), never the next `0000N` (the 5-digit files are legacy and frozen;
two branches picked the same number). A new file must sort after every migration of its module
on main (`scripts/check-migration-order.mjs`, in CI and `task check:changed`; rename it to a fresh
timestamp when it fails): the Helm migration Job runs `goose up` without `-allow-missing`, only
local `task migrate` allows missing versions. No list of schemas exists: `task migrate`, `task lint:migrations` and the Helm
migration Job derive them from `migrations/` (`scripts/migration-modules.sh`: `platform` first,
then alphabetical), which only works because a schema never references another
(`TestUnitsOnlyTouchTheirOwnSchema`). Roll back with `task migrate:down MODULE=<module>` (that
schema's highest applied version); `ALL=1` rolls back every schema's latest, deliberately only
on request. Names and versions are gated by `architecturetest/migration_modules_test.go`.

Closed sets of values (status, kind, priority) are `TEXT NOT NULL` with a named `CHECK`
constraint, **not** PostgreSQL `ENUM` types: an ENUM cannot lose a value, `ALTER TYPE ... ADD
VALUE` has transaction caveats, and pgx cannot bind enum arrays. Adding a value to a `CHECK` is
`DROP CONSTRAINT` + `ADD CONSTRAINT ... NOT VALID` + `VALIDATE CONSTRAINT` in a later migration.
(`tasks.status` and `tasks.priority` are legacy ENUMs; convert them only when a value is added or removed.)
A constraint added to a table that already holds rows follows the same `NOT VALID` then `VALIDATE`
two-step; a brand-new table declares its constraints inline.

## When a command should be safe to retry

Wrap it with `internal/platform/idempotency`: extract the key via
`idempotency.KeyFromContext` in the transport handler, pass it down as an
explicit argument (never read context inside `application`/`domain`), and
call `idempotency.Check`/`Save` inside the same transaction as the write —
see `Repository.Create` in `internal/modules/tasks/features/core/infrastructure/postgres/postgres.go` for the reference implementation.
The **scope** you pass (`"<module>:<user id>"`) namespaces the key per caller;
`Check` takes an advisory lock on `(scope, key)`, which is what makes two racing
requests with one key execute once. Hash only the client-supplied fields, never
generated ids or timestamps. Keys are purged by retention after
`AEDST_RETENTION_IDEMPOTENCY_HOURS`.
Every write RPC a client may queue in its offline outbox (the clients send the outbox item
id as `Idempotency-Key`) must be replay-safe: `CreateTask`, `UpdateTask` and `DeleteTask`
carry the key through Check/Save in the write's transaction (replay returns the first
result; reusing a key for a different request is a Conflict); `CompleteTask`/`ReopenTask`
are idempotent by their guarded SQL. A new queued write needs the same plus a replay test
(`write_idempotency_integration_test.go`, `TestServer_QueuedWritesAreReplaySafe`).

## When a command edits data users can edit concurrently

One statement, not read-modify-write: `COALESCE(sqlc.narg(x), x)` per column plus
`version = version + 1`, and an optional `expected_version` predicate
(`Repository.Update`). No row back → one follow-up read to tell `NotFound` from a
stale version (`Conflict` → `ABORTED`). Validation lives in `domain` (`NewTask`,
`Patch.Normalize`), never only in the transport or protovalidate. Work that must
not be lost when the change commits (a reminder job) is enqueued in the same
transaction (`client.InsertTx`, unique by args), not after it.

## When a table only grows

Ship a `retention.Policy` with it (`internal/platform/retention`; return it from the
module's `Retention` hook) and an index on the timestamp it purges by, created `CONCURRENTLY`.
The purge function deletes at most `limit` rows and returns the count.

## Errors, logging and protection

Return domain errors through `httpserver.ToConnectError`; anything unclassified
becomes a generic `CodeInternal` whose real cause `httpserver.ErrorLogInterceptor`
logs and records on the span — do not log-and-return in handlers. **Access is
deny-by-default**: every procedure is public (`Public`), open to any signed-in
caller (`Roles: modulekit.AnyUser(xv1connect.XServiceName)`) or restricted to roles
(`"/pkg.XOperatorService/*": {"admin"}`); a procedure in none of them fails startup
(`httpserver.ValidateRolePolicyCoverage`, test `TestEveryProcedureIsPublicOrHasABuiltInPolicy`)
and is refused at runtime. An operator service never gets `AnyUser`. "Any user" means
authenticated, not "may see every row": ownership stays in the query (`WHERE owner_id = ...`);
a query without an owner filter is named `Admin*`/`Operator*`/`System*`/`Purge*` or carries
`-- unscoped: <reason>`, and `Admin*`/`Operator*` queries are called only from operator code
(`architecturetest/sql_scoping_test.go`). Deployment overrides go in `AEDST_ROLE_POLICY`
(`/aedst.tasks.v1.TasksService/DeleteTask=admin|support`, `authenticated` = any signed-in
caller), never in handler code. The policy is validated at startup against the procedures
in the protobuf descriptors: an unknown or public procedure fails the deploy. A new service is mounted ONLY with
`modulekit.Mount(mounter, xv1connect.RegisterXServiceHandler, impl, maxBytes)` (`internal/platform/modulekit/mount.go`), called from the module's `Mount` hook (`internal/modules/<name>/module`): that
is what guarantees the protovalidate interceptor, the shared chain, the per-service
message cap and the Connect-Protocol-Version requirement — architecturetest's
`TestEveryConnectHandlerIsMountedThroughTheMounter` fails on a direct
`Register*ServiceHandler` call (or a `connect.NewServer` in a module) or an RPC passed to `router.Handle`. Add its file
descriptor in the module's `Files` too (startup fails otherwise) and its `Roles` entry; a
new RPC on an already declared service inherits that entry. `"/pkg.Service/*=role"` covers a whole service (an exact entry wins);
the built-in default `/aedst.admin.v1.AdminService/*=admin` keeps operator RPCs
closed when `AEDST_ROLE_POLICY` is empty. The server runs connect-go **v2**
(`connectrpc.com/connect/v2`): handlers take and return plain messages, request
headers and the peer come from `connect.CallInfoForServerContext`, errors carry no
metadata (set `Retry-After` on the response header), and interceptors are
`connect.ServerInterceptor`s that wrap every RPC shape, streaming included. Every authenticated
RPC is already covered by the per-user rate limit
(`AEDST_API_RATE_LIMIT_PER_MINUTE`) and every request by load shedding
(`AEDST_MAX_IN_FLIGHT`); a limiter outage degrades to per-replica limits and must never block requests.
DragonflyDB is optional: never add it to a required readiness check or a startup step.

## Before opening a PR

Run `task check` (gen:check, lint incl. `sqlc vet`, arch, vuln, unit tests (CI adds `-race`) — the
same gate CI runs). `task check:full` additionally runs Docker-dependent gates
(migration linting, integration tests) locally.

## Operator (admin) mutations

An operator mutation is an **operator command** the OWNING module offers
(`internal/platform/operator`), never code in admin: in `Setup` the owner calls
`env.OfferOperatorCommand(operator.Command{Action, Prepare, InTx, Apply})` and, in its `Remote`
hook, the same command with only an `Apply` over its own operator client under the process's
service identity (`env.ServiceToken`, `operator.AsService`). References:
`tasks/module/operator.go` (`task.delete`), `notifications/module/operator.go`
(`notification.broadcast`). The action name is the audit log's `action`: never rename one.

Admin is the auditor (`admin/application/commands.go`). For each invocation it runs `Prepare`
(validation before anything is written), then:

- the owner shares admin's database (`env.Self().SharesDatabaseWith(c.Unit)`) and is hosted here:
  ONE transaction holds `InTx` (the owner writes its rows and publishes its events with the
  transaction it is handed) and the `admin.audit_log` entry, so there is never an effect without
  an entry;
- otherwise (own database or another process): the entry is written `pending` with an
  `admin.apply` job in one transaction, and the job calls `Apply` idempotently on the entry id
  (`audit_first.go`, `apply.go`). `Available` refuses up front when `Apply` could never run.

Admin's own RPCs (`DeleteTask`, `BroadcastNotification`) are thin calls into this; an owner can
expose a new mutation on its own operator service and call
`env.OperatorCommands().Run(ctx, actor, action, args, reason)`, which goes through the same
auditor, so admin is not edited. Never add a `*Tx` method to an api for another module to call;
`admin.audit_log` rows may leave `pending` once, through `ResolveAuditEntry` only. Admin still
reads the owners' read interfaces for the overview and task list (`Requires`).

## Background queues and heavy work

River queues: `default` (light jobs) and `media` (image/ffmpeg processing).
`AEDST_JOBS_QUEUES` decides which queues a process works (`default=50,media=2`
by default; empty = insert-only). Helm: `jobs.queues` sets it for the API, and
each `workers:` entry renders its own Deployment with its own `queues`,
`replicas` and `resources` (prod: API `default=50`, worker `media=4`). Every
process registers every worker
(River validates job kinds on insert). Object storage goes only through
`internal/platform/storage`; push providers only through `internal/platform/push`, which wraps the libraries
`webpush-go`, the generated FCM HTTP v1 client (`google.golang.org/api/fcm/v1`) and `apns2` — never hand-write ECE,
VAPID/APNs JWTs or FCM OAuth.

## Images (govips + imgproxy)

Image ingest goes only through `processing.ImageProcessor` (govips/libvips,
`images_vips.go`, build tag `vips`; `images_novips.go` is the stub for default
builds, so unit tests use a fake). It sanitizes the ORIGINAL only: pixel limit
from the header, auto-orient, EXIF/GPS strip, canonical encode. Do not add
thumbnails/previews/format conversions there: sizes and WebP/AVIF are imgproxy's
job (`internal/platform/imgproxy` signs URLs; presets in `imgproxy.PresetsEnv`).
Never run the same operation in both stages, never import `golang.org/x/image`.
The vips path needs cgo + libvips: `task test:vips` / `task build:vips` (CI job
`unit-vips`); it cannot compile on a `CGO_ENABLED=0` machine. See ADR-0015.
