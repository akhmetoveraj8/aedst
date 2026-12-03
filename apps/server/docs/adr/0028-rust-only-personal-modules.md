# ADR-0028: Rust-only product modules for the personal solo-living app

- Status: **Proposed** (owner decision requested 2026-11-30; becomes Accepted only when the owner approves it in
  words). Amends [ADR-0027](0027-backend-profiles-go-hybrid-rust.md) section 4 ("Go is the reference; Rust
  follows") **for the modules listed below only**. Every existing module (`tasks`, `notifications`, `media`, ...)
  keeps ADR-0027 unchanged.
- Scope: `apps/server-rust` (new modules `planner`, `habits`, `finance` in phase 1), `apps/server/api/proto`,
  `apps/server/migrations`, deployment.
- Companion: [ADR-0029](0029-envelope-encryption-personal-data.md) (server-side encryption of personal data).

## Context

The owner is building a personal app for people who live alone: planning, finance, habits, mood, solo
activities, meals, home, self-development, health, a private space, an AI assistant and an optional anonymous
community (twelve areas, delivered in phases; phase plan in `apps/server-rust/specs/README.md`). The owner wants
the whole backend of this product in Rust (2026-11-30). ADR-0027 makes Go the reference and Rust a follower,
which would mean writing every feature twice. For modules that exist only in this product, that price buys
nothing: no Go user of them exists.

## Decision

### 1. Product modules are Rust-only

`planner`, `habits` and `finance` (phase 1) and every later module of this product exist **only** in
`apps/server-rust`. There is no Go implementation, no parity row and no `hybrid` routing for them: the ingress
sends their Connect services (`/aedst.planner.v1.*`, `/aedst.habits.v1.*`, `/aedst.finance.v1.*`) to the Rust
server in every profile. "Core first" becomes **Rust server + Web first** for these modules; Android, Apple and
Desktop still follow only after Core is green.

### 2. What does not change

- **One contract**: the Protobuf files stay in `apps/server/api/proto/aedst/<module>/v1/` under `buf lint` and
  `buf breaking`; Rust generates code at build time (`connectrpc-build`), web uses its generated client.
- **One schema owner**: Goose migrations in `apps/server/migrations/<module>/`. Goose is used as a migration
  tool (a CLI run as a Job), not as a backend. SQLx `migrate` stays rejected: two migration tools on one
  database is worse than one tool written in Go.
- **Identity**: the Rust server is an OIDC resource server (`src/platform/auth`, ADR-0027 section 5). It issues
  no tokens (ADR-0019).
- Owner-scoped queries, deny-by-default access, keyset pagination, cache rules and boundaries of
  `apps/server/AGENTS.md`.

### 3. Background jobs in Rust: `apalis` + `apalis-postgres`

Reminders, recurring plans, habit streak roll-over and bill due dates need scheduled, retried jobs. ADR-0027
section 6 left Rust jobs open and rejected both a hand-built queue and a Rust worker over River's table.
Decision: product modules use **`apalis` 1.3.0 with `apalis-postgres` 1.2.0** (verified on crates.io
2026-11-30; `apalis-postgres` depends on `sqlx ^0.9`, so it shares this server's SQLx 0.9.1). Jobs are
inserted in the same transaction as the state change that causes them (the outbox property River gives Go).
One `src/platform/jobs` module owns the queue; modules see only a `JobScheduler` port.

River stays the queue of every Go module. The two queues never share a job type.

Open item before Accepted: `apalis-postgres` creates its tables through its own SQLx migrations. Either its
schema is copied into a Goose migration pinned to the crate version (preferred, so Goose stays the one owner)
or its setup runs once at deploy. Decided in the first implementation PR, with a test that fails when the
crate's schema and the Goose copy differ.

### 4. Integration events

Phase 1 modules publish no integration events: nothing outside them consumes their changes. When a consumer
appears (the AI assistant in a later phase), the event is a job on the same `apalis` queue, written in the
producer's transaction, payload pinned by golden fixtures as in Go.

## Alternatives considered

- **ADR-0027 as is (Go first, then Rust)**: rejected by the owner: every feature written twice.
- **A Go worker Deployment for jobs (ADR-0027 6a)**: keeps a Go runtime in a "Rust-only" product.
- **`graphile_worker` 0.15.0** (also on SQLx 0.9): smaller community; same schema-ownership problem.
- **`underway`, `sqlxmq`**: last released 2025, on older SQLx.

## Consequences

- No Go reference for these modules: the contract tests and the web client are the only second opinion.
- A second job queue in the system (River for Go, apalis for Rust); operators watch both.
- The Rust server becomes production-critical. **It has never been compiled** (status 2026-11-30); exit
  criterion 1 of ADR-0027 (one green `server-rust-ci` run) becomes a prerequisite of phase 1, not a nice-to-have.
- `docs/content/library-first/server-rust.md`, `approved-crates.txt`, `docs/content/decisions/server.md` and
  `docs/agent/rules.md` are updated in the implementation PR that adds the first crate.

## Revisit when

The Go server gets a user that needs these modules, `apalis` stops releasing for a year, or River publishes a
Rust client (then one queue for both languages becomes possible).
