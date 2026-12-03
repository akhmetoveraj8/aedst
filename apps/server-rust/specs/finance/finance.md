# Spec: finance (accounts, transactions, budgets, savings goals, bills)

Type: Commands and queries
Module: `finance` (Rust-only, ADR-0028)
Status: Draft

## Context

Area 2 of the product plus bill payments from area 7: a person living alone tracks income and expenses, keeps
a monthly budget, saves toward goals and does not miss a bill. This is a **personal ledger only**: the app moves
no money, connects to no bank and gives no investment advice. Closest code to copy: `planner` (this phase) for
CRUD, idempotency and due-date jobs.

Every amount is sealed (ADR-0029), so SQL never sums money: totals are computed in the service after
decryption, bounded to one owner and one period.

Features: `accounts`, `transactions` (with categories), `budgets`, `savings`, `bills`, `reports`.

## Scenarios

**Happy path**

- Given a signed-in user with an account `{name:"Cash", currency:"TJS"}`
- When they call `CreateTransaction{account_id, kind: EXPENSE, amount_minor: 4500, category_id, date,
  payee:"Bazaar", note}` with an `Idempotency-Key`
- Then the transaction is stored with `amount_minor`, `payee` and `note` sealed, `date`, `kind`,
  `category_id`, `currency` clear

- Given a monthly budget `{month:"2026-12", category_id: groceries, limit_minor: 150000}` and expenses of
  120 000 in that category and month
- When the user calls `GetBudgetMonth{month:"2026-12"}`
- Then the groceries line shows `spent 120000, remaining 30000, percent 80`, plus totals of income and expense

- Given a savings goal `{title:"Laptop", target_minor: 800000, currency:"TJS", deadline}`
- When the user calls `AddSavingsContribution{goal_id, amount_minor: 50000, date}`
- Then `saved_minor` rises by 50 000 and `GetSavingsGoal` shows progress and the monthly amount still needed
  to reach the deadline

- Given a bill `{title:"Electricity", amount_minor: 30000, due_day: 10, recurrence: MONTHLY, remind_days_before: 3}`
- When the bill is created
- Then the next occurrence (due 2026-12-10) and a `finance.bill_reminder` job for 2026-12-07 09:00 in the
  user's time zone are created in the same transaction; the job writes an in-app inbox entry unless the
  occurrence is already paid

- Given an unpaid bill occurrence
- When the user calls `MarkBillPaid{occurrence_id, account_id, paid_on}`
- Then the occurrence becomes `PAID`, an `EXPENSE` transaction is created in the same transaction, and the next
  monthly occurrence is created

**Edge cases**

- Given `MarkBillPaid` is retried for an occurrence already `PAID`
- When it runs
- Then the current occurrence is returned and **no second expense** exists (`UPDATE ... WHERE status='DUE'`;
  the transaction is created only when that update returned a row)

- Given a transaction and an account in different currencies
- When `CreateTransaction` runs
- Then `InvalidArgument`: a transaction takes its account's currency (no conversion in phase 1)

- Given a budget month with categories in two currencies
- When `GetBudgetMonth` runs
- Then totals are reported per currency, never added across currencies

- Given `amount_minor <= 0` or above 10^13, a currency that is not ISO 4217, a date before 1900 or more than
  one year in the future
- When a write runs
- Then `InvalidArgument` naming the field (the sign comes from `kind`, never from the amount)

- Given a transfer `{kind: TRANSFER, from_account_id, to_account_id}` with the same currency
- When it is created
- Then one row with both accounts is stored and both account balances change; it is excluded from income and
  expense totals

- Given a category that still has transactions
- When `DeleteCategory` runs
- Then `FailedPrecondition` unless `reassign_to_category_id` is given, which moves them in the same transaction

- Given an id of another user's account, transaction, budget, goal or bill
- When any RPC uses it
- Then `NotFound`

- Given a month with 10 000 transactions (the reporting bound per request)
- When `GetBudgetMonth` runs
- Then it completes within the hot-path budget; above that bound `FailedPrecondition` "too many transactions
  for one report" (bounded memory after decryption)

## Errors

| Condition | `shared::errors::Kind` | Connect code |
| --------- | ---------------------- | ------------ |
| Entity missing or not the caller's | `NotFound` | `not_found` |
| Invalid amount, currency, date, kind or currency mismatch | `Validation` | `invalid_argument` |
| Category in use without reassignment; report bound exceeded; per-user limits (20 accounts, 200 categories, 100 bills) | `FailedPrecondition` | `failed_precondition` |
| Stale `expected_version`; idempotency key reused with another body | `Conflict` | `aborted` |
| Sealed value fails to open; database unavailable | `Unknown` | `internal` |

## API

`apps/server/api/proto/aedst/finance/v1/finance.proto`, service `FinanceService`:

```proto
rpc CreateAccount / ListAccounts / UpdateAccount / ArchiveAccount;          // balance computed, sealed inputs
rpc CreateCategory / ListCategories / UpdateCategory / DeleteCategory;      // default set seeded on first use
rpc CreateTransaction / GetTransaction / ListTransactions / UpdateTransaction / DeleteTransaction;
rpc SetBudget(SetBudgetRequest) returns (SetBudgetResponse);                // upsert (month, category)
rpc GetBudgetMonth(GetBudgetMonthRequest) returns (GetBudgetMonthResponse);
rpc CreateSavingsGoal / GetSavingsGoal / ListSavingsGoals / UpdateSavingsGoal / DeleteSavingsGoal;
rpc AddSavingsContribution(AddSavingsContributionRequest) returns (AddSavingsContributionResponse);
rpc CreateBill / ListBills / UpdateBill / DeleteBill;
rpc ListBillOccurrences(ListBillOccurrencesRequest) returns (ListBillOccurrencesResponse); // due, paid, overdue
rpc MarkBillPaid(MarkBillPaidRequest) returns (MarkBillPaidResponse);       // guarded
```

Every write takes `Idempotency-Key`; updates take `expected_version`.

| Field (Transaction) | Type | Required | Sealed | Description |
| ------------------- | ---- | -------- | ------ | ----------- |
| kind | enum `INCOME`, `EXPENSE`, `TRANSFER` | yes | no | |
| amount_minor | int64 1-10^13 | yes | yes | minor units (dirams, kopeks, cents) |
| currency | string ISO 4217 | out | no | from the account |
| account_id / to_account_id | string | yes / transfer only | no | |
| category_id | string | income/expense | no | |
| date | `google.type.Date` | yes | no | |
| payee, note | string 0-200 / 0-2 000 | no | yes | |

Amounts are `int64` minor units on the wire and in the sealed value: never floating point.

## Events

None published. Jobs (`apalis`, queue `finance`): `finance.bill_reminder{occurrence_id}`,
`finance.bill_roll{bill_id}` (creates the next occurrence if the user never marks one paid).

## Cross-module dependencies

None in phase 1. The reminder inbox is shared in shape with `planner` but owned per module; a common
`notifications` module for Rust is a later decision.

## NFR

- Idempotency: every write; `MarkBillPaid` additionally guarded in SQL.
- Hot path: `ListTransactions` (index `(owner_id, date DESC, id DESC)`), `GetBudgetMonth` (bounded, see above).
- Not financial advice: no RPC recommends investments; the app only records what the user enters.
