# Spec: platform/envelope-encryption

Type: Platform capability (no RPC)
Module: `src/platform/crypto` (Rust)
Status: Draft

## Context

Implements [ADR-0029](../../../server/docs/adr/0029-envelope-encryption-personal-data.md): every product module
stores user-written text and money amounts sealed with a per-user data key (DEK), which is itself wrapped by a
server key-encryption key (KEK). A database dump or backup alone reveals no personal content.

## Scenarios

**Happy path**

- Given a user with no row in `crypto.user_keys`
- When a module asks for the user's `Sealer` inside a write transaction
- Then a random 32-byte DEK is generated, wrapped with the current KEK (AAD `"aedst/dek/v1" || owner_id`),
  inserted with `INSERT ... ON CONFLICT (owner_id) DO NOTHING RETURNING`, and the same DEK seals the fields

- Given a user with a stored wrapped DEK
- When a module seals `("planner.items.title", row_id, "Buy milk")` and later opens it
- Then `open` returns `"Buy milk"`, and the stored bytes start with `0x01`, contain a 12-byte nonce and are
  `29 + len(plaintext)` bytes long

**Edge cases**

- Given two requests of the same new user race to create the DEK
- When both insert into `crypto.user_keys`
- Then exactly one DEK is stored and both requests seal with it (the loser re-reads after `DO NOTHING`)

- Given a sealed value of row A
- When it is copied into row B (or another column, or another user's row) and opened
- Then `open` fails with `Kind::Unknown` (client sees `Internal`) and an integrity error is logged with table,
  column and row id, never the bytes

- Given the same plaintext sealed twice
- When the two outputs are compared
- Then they differ (fresh random nonce per seal)

- Given `AEDST_DATA_KEK_VERSION=2` and a DEK wrapped under version 1 listed in `AEDST_DATA_PREVIOUS_KEKS`
- When the user's data is read
- Then it opens; the `crypto.rewrap_dek` job re-wraps the DEK under version 2 and sets `rotated_at`

- Given a wrapped DEK whose KEK version is not configured
- When the user's data is read
- Then the request fails with `Unavailable` and a startup-independent alert metric
  `aedst_crypto_unknown_kek_total` is incremented; nothing is re-generated (that would destroy data)

- Given `AEDST_ENV` is `staging` or `production` and `AEDST_DATA_KEK` is missing or not 32 bytes
- When the server starts
- Then it refuses to start with a configuration error naming the variable, not its value

- Given an account deletion
- When `crypto::shred(owner_id)` runs
- Then the `user_keys` row is deleted first, in its own committed transaction, before any data row; every later
  `open` for that owner fails with `NotFound`

- Given any log line, trace attribute, job argument or error message produced by this module
- When it is inspected in tests
- Then it contains no DEK, KEK or plaintext (asserted by a test that seals a canary string and scans captured
  logs and spans)

## Errors

| Condition | `shared::errors::Kind` | Connect code |
| --------- | ---------------------- | ------------ |
| Ciphertext fails authentication (tampered, moved, wrong AAD) | `Unknown` | `internal` |
| KEK version of a stored DEK is not configured | `Unavailable` | `unavailable` |
| Owner key shredded (account deleted) | `NotFound` | `not_found` |
| Random generator failure | `Unknown` | `internal` |
| Database unavailable | `Unknown` (`database::wrap`) | `internal` |

## API

No RPC. Rust interface used by modules (application layer sees only the port):

```rust
pub trait SealerFactory: Send + Sync {
    async fn for_owner(&self, tx: &mut PgConnection, owner: OwnerId) -> Result<Sealer, Error>;
}
impl Sealer {
    pub fn seal(&self, field: Field, row: Uuid, plaintext: &[u8]) -> Result<Vec<u8>, Error>;
    pub fn open(&self, field: Field, row: Uuid, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error>;
}
```

`Field` is a `&'static str` constant per column (`"finance.transactions.amount"`); amounts are sealed as
8-byte big-endian `i64` minor units.

Schema (Goose, `apps/server/migrations/crypto/`):

| Column | Type | Notes |
| ------ | ---- | ----- |
| owner_id | uuid PK | |
| kek_version | smallint NOT NULL | CHECK 1-255 |
| wrapped_dek | bytea NOT NULL | 1 + 12 + 32 + 16 = 61 bytes, CHECK length |
| created_at, rotated_at | timestamptz | |

Configuration: `AEDST_DATA_KEK`, `AEDST_DATA_KEK_VERSION`, `AEDST_DATA_PREVIOUS_KEKS` (secrets: Helm secret, never
values files).

Libraries: `aws-lc-rs` 1.19.0 (`aead::{LessSafeKey, UnboundKey, AES_256_GCM, Nonce, Aad}`,
`rand::SystemRandom`), `zeroize` 1.9.2 (verified on crates.io 2026-11-30); added through the `add-dependency`
skill.

## Events

None.

## Cross-module dependencies

Every product module depends on this platform capability; it depends on no module.

## NFR

- Idempotency: DEK creation is idempotent by `ON CONFLICT DO NOTHING`.
- Timeout: one extra indexed read per request (unwrap is microseconds).
- Hot path: yes (every read of a sealed column). No cache in phase 1; measure before adding one.
- Tests: known-answer test against a fixed key and nonce; property test seal/open round trip; tamper tests for
  every byte position; the canary log test above.
