# Spec: habits (habits, check-ins, rituals, challenges)

Type: Commands and queries
Module: `habits` (Rust-only, ADR-0028)
Status: Draft

## Context

Area 3 of the product: build discipline alone. A user defines habits ("drink 2 l of water", "no phone after
22:00"), checks them in daily, groups them into morning and evening rituals, sees streaks and progress, and
runs personal challenges ("30 days of running"). Closest code to copy: `planner` (this phase) for CRUD and
idempotency, `tasks` complete/reopen for the guarded check-in.

Features: `definitions` (habits and rituals), `checkins`, `challenges`, `progress` (streaks and statistics).

## Scenarios

**Happy path**

- Given a signed-in user
- When they call `CreateHabit{name:"Read 20 pages", schedule:{days:[MON..SUN]}, target:{count:1},
  ritual: MORNING}` with an `Idempotency-Key`
- Then the habit is stored with `name` sealed, schedule and ritual clear, `archived=false`

- Given a daily habit
- When the user calls `CheckIn{habit_id, date:"2026-12-01", value:1, time_zone}`
- Then a check-in row `(habit_id, date)` is stored and `GetProgress` shows `current_streak` increased by one

- Given habits in the `MORNING` ritual
- When the user calls `GetRitual{ritual: MORNING, date, time_zone}`
- Then the habits scheduled for that weekday come back in the user's order with today's check-in state

- Given a challenge `{title:"30 days running", habit_id, start:"2026-12-01", days:30}`
- When the user checks the habit in on 30 scheduled days in the window
- Then the challenge becomes `COMPLETED` in the transaction of the 30th check-in

**Edge cases**

- Given a check-in already exists for `(habit_id, date)`
- When `CheckIn` is called again with the same value (retry, two devices)
- Then the stored check-in is returned unchanged (`INSERT ... ON CONFLICT (habit_id, date) DO NOTHING`), the
  streak does not double-count; with a different value it updates `value` only

- Given a check-in for a date in the future of the user's `time_zone`, or more than 7 days in the past
- When `CheckIn` runs
- Then `InvalidArgument` (backfill window is 7 days, so streaks cannot be rewritten later)

- Given a habit scheduled Mon/Wed/Fri
- When the user skips Tuesday
- Then the streak is not broken (streaks count scheduled days only); a missed Wednesday resets it to 0

- Given `UndoCheckIn{habit_id, date}` for a check-in that does not exist
- When it runs
- Then success with no change (idempotent delete)

- Given a challenge window that ends with fewer scheduled check-ins than required
- When the `habits.challenge_close` job runs at the window end (user's time zone)
- Then the challenge becomes `FAILED`; running the job twice changes nothing (guarded `WHERE status='ACTIVE'`)

- Given a habit of another user
- When any habit, check-in or challenge RPC is called with its id
- Then `NotFound`

- Given an archived habit
- When `CheckIn` is called
- Then `FailedPrecondition` "habit is archived"; its history stays readable

- Given name empty or over 200 characters, more than 100 active habits, `target.count` outside 1-1000
- When a write runs
- Then `InvalidArgument` or `FailedPrecondition` (limit)

## Errors

| Condition | `shared::errors::Kind` | Connect code |
| --------- | ---------------------- | ------------ |
| Habit, check-in or challenge missing or not the caller's | `NotFound` | `not_found` |
| Invalid field, date outside the backfill window, unknown time zone | `Validation` | `invalid_argument` |
| Habit archived; 100 active habits; 20 active challenges | `FailedPrecondition` | `failed_precondition` |
| Stale `expected_version`; idempotency key reused with another body | `Conflict` | `aborted` |
| Sealed value fails to open; database unavailable | `Unknown` | `internal` |

## API

`apps/server/api/proto/aedst/habits/v1/habits.proto`, service `HabitsService`:

```proto
rpc CreateHabit / GetHabit / ListHabits / UpdateHabit / ArchiveHabit / DeleteHabit; // Idempotency-Key on writes
rpc ReorderRitual(ReorderRitualRequest) returns (ReorderRitualResponse);           // full ordered id list
rpc GetRitual(GetRitualRequest) returns (GetRitualResponse);                       // MORNING, EVENING, ANYTIME
rpc CheckIn(CheckInRequest) returns (CheckInResponse);                             // idempotent per (habit, date)
rpc UndoCheckIn(UndoCheckInRequest) returns (UndoCheckInResponse);                 // idempotent
rpc ListCheckIns(ListCheckInsRequest) returns (ListCheckInsResponse);              // date range, max 366 days
rpc GetProgress(GetProgressRequest) returns (GetProgressResponse);                 // streaks, completion rate
rpc CreateChallenge / GetChallenge / ListChallenges / AbandonChallenge;
```

| Field (Habit) | Type | Required | Sealed | Description |
| ------------- | ---- | -------- | ------ | ----------- |
| name, note | string 1-200 / 0-2 000 | yes / no | yes | |
| schedule.days | repeated `google.type.DayOfWeek` | yes | no | at least one |
| target.count, target.unit | int32 1-1000, string 0-20 | yes / no | count no, unit yes | "2" "litres" |
| ritual | enum `MORNING`, `EVENING`, `ANYTIME` | no | no | default `ANYTIME` |
| ritual_position | int32 | out | no | set by `ReorderRitual` |
| remind_at | `google.type.TimeOfDay` | no | no | daily reminder (phase 1b with Web Push) |
| archived, version, created_at | | out | no | |

| Field (Progress) | Type | Description |
| ---------------- | ---- | ----------- |
| current_streak, best_streak | int32 | scheduled days in a row |
| completion_rate_30d | double | done / scheduled over the last 30 days |

## Events

None published. Jobs (`apalis`, queue `habits`): `habits.challenge_close{challenge_id}` at the window end.

## Cross-module dependencies

None in phase 1.

## NFR

- Idempotency: `Idempotency-Key` on create/update/delete; `CheckIn`/`UndoCheckIn` idempotent by key
  `(habit_id, date)`.
- Hot path: `GetRitual`, `CheckIn` (index `(owner_id, habit_id, date)`); streaks computed from at most 400 rows.
- Retention: none (history is the product); deleted with the habit.
