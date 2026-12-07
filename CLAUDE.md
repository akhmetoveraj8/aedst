@AGENTS.md

# Start here

Agent map: `docs/agent/INDEX.md` (read only the rows for your platform and task).

## Commands (use `task`, not ad-hoc commands)

| Command | Use |
|---|---|
| `task --list` | Everything available |
| `task doctor` | Which toolchains exist here and which verification level is possible |
| `task verify:<server\|web\|android\|apple\|desktop>` | Print the exact verification commands for a platform |
| `task check` | Cheap cross-platform checks: naming, file size, colors, i18n, boundaries, knip, migrations, tokens |
| `task check:file-size` / `check:colors` / `check:i18n` / `check:boundaries` / `check:naming` | One check at a time |
| `task lint` / `task test` / `task build` | Every platform whose toolchain is installed |
| `pnpm --dir packages/design-tokens build` | Regenerate design tokens for all platforms (never hand-edit generated files) |

## Where the rules live

| What | Where |
|---|---|
| Naming, file size | `CONVENTIONS.md` and `docs/agent/conventions/<platform>.md` |
| Approved libraries, version policy, rejections | `docs/content/library-first.md` and `docs/content/library-first/<platform>.md` |
| Which engine or product for a scenario (DB, cache, queue, search, media, SFU, proxy), native-first and scale triggers | `docs/content/engineering/technology-selection.mdx` (+ `-data`, `-media`, `-infra`, `-clients`) |
| Decisions and "revisit when" | `docs/content/decisions.md` and `docs/content/decisions/<platform>.md` |
| Quality bar: modern language features, API design, security, performance | `docs/agent/quality-bar.md` and `docs/content/engineering/` (skills `api-design`, `quality-pass`) |
| UI kit parity, tokens | `docs/content/ui-kit.md`, `packages/design-tokens/README.md` |
| i18n (en, ru, tg, uz, ar) | `docs/content/i18n.md` |
| Per-app rules | `apps/server/AGENTS.md`, `apps/web/AGENTS.md` (+ `apps/web/{app,admin,marketing}/AGENTS.md`), platform ADRs |

## Verification status (be honest)

<!-- status:start (generated from docs/agent/status.json by scripts/status-sync.mjs; do not edit) -->
Server and Web (profile Core) build and test locally and are the default working mode; `task` aggregates run Core only (`PROFILE=full` adds the rest). GitHub CI has never run green, and the server's integration tests (Postgres, River) have not run. Android, Apple and Desktop are frozen: Android compiles (2026-11-25) but `assembleDebug`, part of the tests and device runs are UNVERIFIED, Apple was never compiled, Desktop passes its gates on Windows only. Gateway is EXPERIMENTAL (off by default; compiled and tested on Windows only, 2026-11-28). Server-Rust (`apps/server-rust`, ADR-0027) is EXPERIMENTAL and was never compiled. Do not claim the frozen platforms build. Details and exit criteria: `docs/content/status.md`.
<!-- status:end -->

## Working rules

- **Core first: Server (backend) and Web first.** Build and verify every feature on Server + Web before any other platform; Android, Apple, Desktop and Gateway follow only after Core is green (`docs/agent/rules.md`, "Core first").
- Several sessions may share one working tree: do not run git commit, checkout, stash, reset or rebase unless the user asks. When you commit, stage your own files by path (bulk `git add -A` / `git commit -a` is refused by a hook).
- Never revert or overwrite an uncommitted change another session made, even when it breaks your install or build: stop and tell the user which file and which failure.
- Verify every version against its registry; write `UNVERIFIED` if you cannot.
- Prefer the Write/Edit tools over shell heredocs for file bodies on Windows (apostrophes and backslashes get mangled).
- `LICENSE` is Apache-2.0, chosen by the owner. Do not replace or edit it.
