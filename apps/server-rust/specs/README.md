# Personal solo-living app: backend specs (Rust-only)

Status: **Draft**, waiting for owner approval (2026-11-30).
Decisions: [ADR-0028](../../server/docs/adr/0028-rust-only-personal-modules.md) (Rust-only modules, `apalis`
jobs) and [ADR-0029](../../server/docs/adr/0029-envelope-encryption-personal-data.md) (per-user envelope
encryption). Both are **Proposed** until the owner approves them in words.

## The twelve areas and their phase

| # | Area (owner's list) | Module | Phase |
|---|---|---|---|
| 1 | Planning: daily and weekly plans, calendar, reminders, tasks, monthly and yearly goals | `planner` | **1** |
| 3 | Habits and discipline: habit tracking, morning and evening rituals, progress, personal challenges | `habits` | **1** |
| 2 | Finance: income and expenses, budget, savings, financial goals | `finance` | **1** |
| 7 | Home: bill payments (phase 1, inside `finance`); cleaning, chores schedule, home supplies (phase 3) | `finance`, `home` | 1 / 3 |
| 4 | Emotional state: mood diary, thoughts, emotions, relaxation practices | `wellbeing` | 2 |
| 10 | Private space: private diary, notes and ideas, memories, voice notes | `journal` | 2 |
| 9 | Healthy lifestyle: sleep, activity, water and walks, self-care | `health` | 3 |
| 6 | Food and shopping: meal planning, grocery list, recipes for one, weekly shopping plan | `meals` | 3 |
| 8 | Self-development: books, languages, courses, achievements | `growth` | 3 |
| 5 | Solo activities: ideas, places, solo travel, wish list | `activities` | 3 |
| 11 | AI assistant: plans the day, builds a schedule, distributes tasks, suggests free-time ideas | `assistant` | 4 (needs data from phases 1-3) |
| 12 | Community: interests, like-minded people, anonymous chat, no forced contact | `community` | 5 (needs moderation, abuse reporting, a separate safety spec) |

## Phase 0: platform work that phase 1 depends on (no user-visible feature)

1. Rust toolchain on the build machine and one green `server-rust-ci` run (ADR-0027 exit criterion 1).
2. `src/platform/crypto`: [envelope encryption](platform/envelope-encryption.md).
3. `src/platform/jobs`: `apalis` + `apalis-postgres`, transactional enqueue (ADR-0028 section 3).
4. `src/platform/idempotency`: Rust port of `internal/platform/idempotency` over the same
   `platform.idempotency_keys` table (scope, key, request hash, advisory lock), so queued offline writes are
   replay-safe exactly as in Go.
5. Write path through SQLx transactions (`platform::database::with_tx`), optimistic `version` updates.

## Phase 1 specs

- [planner](planner/planner.md): plans, plan items (tasks), goals, reminders.
- [habits](habits/habits.md): habits, check-ins, rituals, challenges, streaks.
- [finance](finance/finance.md): accounts, categories, transactions, budgets, savings goals, bills.

Web screens follow the `client-recipe` skill after the server side of each module is green (Core = Rust server +
Web for these modules, ADR-0028). Reminder delivery in phase 1 is the in-app inbox; Web Push is phase 1b.

## Rules shared by every phase 1 module

- Every procedure requires a signed-in caller (`authenticated`); there is no operator service in phase 1.
- Every row has `owner_id` (the ADR-0027 owner id) and every query filters by it; a foreign id answers
  `NotFound`, never `PermissionDenied`.
- User-written text and money amounts are sealed (ADR-0029); dates, enums and ids stay clear.
- Every create/update/delete a client can queue offline takes `Idempotency-Key`; state transitions
  (complete, check in, mark paid) are idempotent by guarded SQL.
- Lists are keyset-paginated with the shared page token; page size 1-100, default 50.
- Time zone: each request that depends on "today" carries an IANA `time_zone`; the server never assumes UTC
  for a user's day.
- Strings shown to users live in `packages/i18n/<module>/` in en, ru, tg, uz, ar.
