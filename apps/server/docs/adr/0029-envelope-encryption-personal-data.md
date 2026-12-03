# ADR-0029: Server-side envelope encryption of personal data

- Status: **Proposed** (owner chose the model on 2026-11-30: server-side, one key per user; becomes Accepted when
  the owner approves this text in words).
- Scope: `apps/server-rust` (`src/platform/crypto`, every product module of [ADR-0028](0028-rust-only-personal-modules.md)).
- Implements the "revisit when" of the webhooks secretbox decision (`docs/content/decisions/server.md`): a second
  module needs encryption at rest, and keys must be able to move to a KMS.

## Context

The app stores plans, money, habits and later diaries and voice notes of people living alone. A leaked
database dump or backup must not reveal them. The owner chose **server-side** encryption over end-to-end, so the
AI assistant, reminders with text, statistics and server-side search keep working. The price, stated plainly:
the running server can decrypt; this protects data at rest (disk, dump, backup, a read-only SQL leak), not
against a compromised server process or an operator with the master key.

## Decision

### 1. Envelope encryption, one data key per user

- **KEK** (key-encryption key): 32 random bytes, `AEDST_DATA_KEK` (base64) with `AEDST_DATA_KEK_VERSION`
  (1-255); older keys in `AEDST_DATA_PREVIOUS_KEKS` (`version:base64,...`) open old rows during rotation.
  Staging and production refuse to start without it. Later the KEK moves to a KMS behind the same `KeyWrapper`
  port (wrap/unwrap calls, the KEK never leaves the KMS).
- **DEK** (data-encryption key): 32 random bytes per user, created on the user's first write, stored only wrapped
  in `crypto.user_keys(owner_id PK, kek_version, wrapped_dek, created_at, rotated_at)`.
- Wrapping: AES-256-GCM under the KEK; additional data = `"aedst/dek/v1" || owner_id`, so a wrapped key copied
  to another user does not open.

### 2. Sealed field format (same shape as the webhooks secretbox)

`version byte (0x01) || nonce (12 random bytes) || ciphertext || tag (16)`, stored as `bytea`.
Additional data = `"<table>.<column>" || row_id || owner_id`: a ciphertext moved to another row, column or user
fails to open with `Internal` (and is logged as an integrity error without the value).

AES-256-GCM with random 96-bit nonces is safe up to 2^32 seals per key; one key per user keeps every key far
below that. Library: **`aws-lc-rs` 1.19.0** (`aead::AES_256_GCM`, `rand::SystemRandom`), already the TLS crypto
provider of this server (SQLx, reqwest, jsonwebtoken), so no new cryptography is introduced. **`zeroize`
1.9.2** clears raw key bytes (Desktop already uses the same version). Both verified on crates.io 2026-11-30.

### 3. What is encrypted and what is not

| Encrypted (sealed `bytea`) | Clear (needed by SQL) |
|---|---|
| Every user-written text: titles, notes, descriptions, payee, category and habit names, goal text, reminder text | Ids, `owner_id`, foreign keys |
| Money amounts and balances | Dates and times (plan day, due date, transaction date) for range queries and jobs |
| Anything a later module adds that the user typed, said or recorded | Enum states (`todo`, `done`), currency code, recurrence rule, `version`, timestamps |

Consequences: no SQL `LIKE`, `ORDER BY` or `SUM` on sealed columns. Lists sort by clear dates/ids; money totals
and budgets are computed in the service after decryption (bounded: one user's month). Search over sealed text,
if needed, is a later decision (blind index or in-memory filter), not part of phase 1. The metadata in the
clear column is visible to whoever reads the database: when, how many, which category id.

### 4. Rules

- Only `src/platform/crypto` touches keys and AEAD. Modules see `Sealer` (`seal(field, row, plaintext)` /
  `open(...)`) obtained per request for the caller's owner id; repositories store and read `Vec<u8>`.
- DEKs live only in process memory, at most for one request (no cache in phase 1; an in-process cache with a
  short TTL is allowed later if a profile shows unwrap cost). **Never** in DragonflyDB, logs, job arguments,
  errors or traces. Job arguments carry ids; the worker opens the row itself.
- Deleting an account deletes its `user_keys` row first: every row and every backup copy of that user becomes
  unreadable (crypto-shredding), then the rows are deleted.
- KEK rotation: new rows are wrapped with the current version; a River-free `apalis` job re-wraps old DEKs
  (cheap: one row per user; data rows are never re-encrypted for a KEK rotation).

## Alternatives considered

- **End-to-end for everything**: rejected by the owner: breaks the AI assistant, server search and reminders.
- **E2E only for the diary**: rejected for now; can be added to the private-space module later without changing
  this ADR.
- **PostgreSQL TDE / disk encryption only**: protects the disk but not a dump, a backup copy or an SQL read.
- **`pgcrypto`**: the key would travel in SQL statements and appear in database logs.
- **RustCrypto `aes-gcm`**: a second AEAD implementation next to the aws-lc-rs we already ship.

## Revisit when

A KMS is available in the target cloud (move the KEK), a profile shows DEK unwrap in the hot path (add the
in-process cache), or the owner wants end-to-end encryption for the private diary.
