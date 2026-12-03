# Spec: planner (plans, items, goals, reminders)

Type: Commands and queries
Module: `planner` (Rust-only, ADR-0028)
Status: Draft

## Context

Area 1 of the product: a person living alone plans their own day and week, keeps a task list, sets goals for
the month and the year, and gets reminded. Closest existing code to copy: `tasks` (Go
`internal/modules/tasks`, Rust read path `src/modules/tasks`): same CRUD shape, keyset lists, guarded
complete/reopen, idempotent creates, reminders enqueued in the write's transaction. The template's `tasks`
module and its table stay untouched; `planner` owns new tables in schema `planner`.

Features (`src/modules/planner/features/`): `items` (tasks with an optional day), `goals`, `reminders`,
`agenda` (read model for a day/week).

## Scenarios

**Happy path**

- Given a signed-in user
- When they call `CreateItem{title:"Pay rent", plan_date:"2026-12-01", time_zone:"Asia/Dushanbe"}` with an
  `Idempotency-Key`
- Then an item is stored with `status=todo`, `title` sealed, `plan_date` clear, `version=1`, and returned

- Given items on 2026-12-01 and 2026-12-03
- When the user calls `GetAgenda{from:"2026-12-01", to:"2026-12-07", time_zone}`
- Then both items come back grouped by day, plus goals whose period covers the range, plus reminders due in it

- Given a goal `{period: MONTH, period_start:"2026-12-01", title:"Read 2 books"}` and three items linked to it,
  one done
- When the user calls `GetGoal`
- Then `progress` is `{done:1, total:3}` (computed from linked items; a goal may also carry a manual
  `progress_percent`)

- Given an item with `remind_at = 2026-12-01T08:00 Asia/Dushanbe`
- When the item is created
- Then a `planner.reminder_due` job is enqueued in the same transaction, scheduled at that instant; at run time
  it writes an inbox entry `planner.reminders_inbox` (text sealed) unless the item is done or deleted

**Edge cases**

- Given an item that belongs to another user
- When `GetItem`, `UpdateItem`, `DeleteItem`, `CompleteItem` is called with its id
- Then `NotFound`

- Given an item already `done`
- When `CompleteItem` is called again (retry, two devices)
- Then the current item is returned unchanged (`UPDATE ... WHERE status <> 'done'`), `completed_at` and
  `version` do not change

- Given `UpdateItem{expected_version:3}` while the stored version is 4
- When it runs
- Then `Aborted` (`Kind::Conflict`), nothing changes

- Given the same `Idempotency-Key` replayed with the same body
- When `CreateItem` runs again
- Then the first result is returned and no second row or reminder job exists; with a different body: `Conflict`

- Given an item whose `remind_at` moves from 08:00 to 09:00
- When `UpdateItem` runs
- Then the old job is cancelled and a new one enqueued in the same transaction (job unique by
  `(item_id, remind_at)`); a job that fires for a stale `remind_at` does nothing

- Given a recurring item `recurrence: "FREQ=WEEKLY;BYDAY=MO"` (RFC 5545 subset: DAILY, WEEKLY+BYDAY,
  MONTHLY+BYMONTHDAY, COUNT, UNTIL)
- When it is completed
- Then the next occurrence is created in the same transaction with the next `plan_date`; completing twice does
  not create two occurrences

- Given `title` empty or longer than 500 characters, `notes` longer than 10 000, `plan_date` outside
  1900-2200, an unknown `time_zone`, or a recurrence outside the subset
- When a write is called
- Then `InvalidArgument` naming the field

- Given a user with 5 000 open items (the per-user limit)
- When `CreateItem` is called
- Then `FailedPrecondition` "item limit reached"

## Errors

| Condition | `shared::errors::Kind` | Connect code |
| --------- | ---------------------- | ------------ |
| Item, goal or reminder missing or not the caller's | `NotFound` | `not_found` |
| Invalid field, time zone, date or recurrence | `Validation` | `invalid_argument` |
| Stale `expected_version`; idempotency key reused with another body | `Conflict` | `aborted` |
| Per-user limit reached (5 000 open items, 200 active goals) | `FailedPrecondition` | `failed_precondition` |
| Sealed value fails to open | `Unknown` | `internal` |
| Database unavailable | `Unknown` | `internal` |

## API

`apps/server/api/proto/aedst/planner/v1/planner.proto`, service `PlannerService`:

```proto
rpc CreateItem(CreateItemRequest) returns (CreateItemResponse);       // Idempotency-Key
rpc GetItem(GetItemRequest) returns (GetItemResponse);
rpc ListItems(ListItemsRequest) returns (ListItemsResponse);           // filters: status, date range, goal_id
rpc UpdateItem(UpdateItemRequest) returns (UpdateItemResponse);       // Idempotency-Key, expected_version
rpc DeleteItem(DeleteItemRequest) returns (DeleteItemResponse);       // Idempotency-Key
rpc CompleteItem(CompleteItemRequest) returns (CompleteItemResponse); // guarded
rpc ReopenItem(ReopenItemRequest) returns (ReopenItemResponse);       // guarded
rpc CreateGoal / GetGoal / ListGoals / UpdateGoal / DeleteGoal;      // same rules as items
rpc GetAgenda(GetAgendaRequest) returns (GetAgendaResponse);          // day or week view, max 31 days
rpc ListInbox(ListInboxRequest) returns (ListInboxResponse);          // fired reminders, newest first
rpc MarkInboxRead(MarkInboxReadRequest) returns (MarkInboxReadResponse);
```

| Field (Item) | Type | Required | Sealed | Description |
| ------------ | ---- | -------- | ------ | ----------- |
| id | string (UUID v7) | out | no | |
| title | string 1-500 | yes | yes | |
| notes | string 0-10 000 | no | yes | |
| status | enum `TODO`, `DONE` | out | no | |
| priority | enum `LOW`, `NORMAL`, `HIGH` | no | no | default `NORMAL` |
| plan_date | `google.type.Date` | no | no | the day it is planned for; absent = backlog |
| plan_time | `google.type.TimeOfDay` | no | no | optional slot in the day |
| remind_at | `google.protobuf.Timestamp` | no | no | |
| recurrence | string | no | no | RFC 5545 subset |
| goal_id | string | no | no | must be the caller's goal |
| version, created_at, updated_at, completed_at | | out | no | |

| Field (Goal) | Type | Required | Sealed | Description |
| ------------ | ---- | -------- | ------ | ----------- |
| title, description | string 1-500 / 0-5 000 | yes / no | yes | |
| period | enum `WEEK`, `MONTH`, `QUARTER`, `YEAR` | yes | no | |
| period_start | `google.type.Date` | yes | no | normalised to the period's first day |
| progress_percent | int32 0-100 | no | no | manual progress when no items are linked |
| status | enum `ACTIVE`, `ACHIEVED`, `DROPPED` | out | no | |

## Events

None published (ADR-0028 section 4). Jobs (`apalis`, own queue `planner`): `planner.reminder_due{item_id,
remind_at}`; ids only, never text.

## Cross-module dependencies

None in phase 1. The `assistant` module (phase 4) will read through `planner::api`.

## NFR

- Idempotency: `Idempotency-Key` on create, update, delete (offline outbox); complete/reopen guarded in SQL.
- Timeout: standard request timeout.
- Hot path: `GetAgenda` and `ListItems` (index `(owner_id, plan_date, id)` and `(owner_id, status, id)`).
- Retention: inbox entries purged 90 days after read.
