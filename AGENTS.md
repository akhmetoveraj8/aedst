# AEDST — AI agent instructions

Start at **[docs/agent/INDEX.md](docs/agent/INDEX.md)**. It routes you to the few files that apply to your platform and task; do not read the whole docs tree. Full text of these rules: [docs/agent/rules.md](docs/agent/rules.md).

**Core first: Server (backend) and Web first.** Build and verify every feature on Server + Web before any other platform; Android, Apple, Desktop and Gateway follow only after Core is green ([rule](docs/agent/rules.md#core-first)).

Always applicable:

1. **[CONVENTIONS.md](CONVENTIONS.md)**: naming for the 5 platforms (Web, Server, Android, Apple, Desktop) and the file-size policy. **Must** rules are enforced by linters and `scripts/check-naming.sh`.
2. **[docs/content/library-first.md](docs/content/library-first.md)**: Library-First standard; platform stack pages are linked from it.
3. **[docs/agent/decisions-digest.md](docs/agent/decisions-digest.md)**: one generated line per recorded decision with its `file:line`; scan your platform's section, then open only the rows you need in `docs/content/decisions/` (never read a decision page whole). If a proposal contradicts an Accepted decision, do not implement or re-propose it.
4. **[docs/agent/quality-bar.md](docs/agent/quality-bar.md)**: the senior-level bar (modern features of the pinned toolchain, API design, security, performance); full pages in `docs/content/engineering/`. Run the `quality-pass` skill before reporting a change done; start API work with the `api-design` skill.
5. **[docs/content/engineering/technology-selection.mdx](docs/content/engineering/technology-selection.mdx)**: before choosing any engine or product (database, cache, queue, search, vectors, media codec, SFU, proxy, client mechanism): correctness first, then performance per unit of hardware; native engines without GC (C, C++, Rust, Zig) in the data plane; a measured trigger and a decision row for every move up the ladder.
6. The `AGENTS.md` of the app you touch (`apps/server`, or `apps/web` and then the one web project `app` / `admin` / `marketing` you work in, see [docs/content/web/projects.md](docs/content/web/projects.md)) and platform ADRs (`apps/server/docs/adr/`, `apps/desktop/docs/adr/`).

## Never write insecure code

No `eval`, shell strings, string-built SQL, raw HTML sinks, disabled TLS checks, weak crypto, tokens in browser storage or literal secrets. A hook refuses them at write time and `task check:dangerous` in CI; a refused edit means use the safe form, never rephrase or waive it yourself. Full rule: [docs/content/engineering/ai-safe-code.md](docs/content/engineering/ai-safe-code.md).

## The one rule that matters most

**Do not write code that an existing library or platform already does.** Before creating a utility, hook, component, service, repository, parser, formatter, validator or other abstraction, check in this order: standard library, platform API, libraries already in this repo's `package.json` / `go.mod` / `build.gradle.kts` / `Package.swift` / `Cargo.toml`, existing code in this repo. Write custom code only for a documented technical reason (missing functionality, unsupported platform, incompatible API, unacceptable performance, security/compliance, project-specific domain logic), never "it is simpler to write myself" or "it is only 50 lines".

Approved stack per platform: Web (React Hook Form, Zod, date-fns, dnd-kit, shadcn/ui via `apps/web/shared/ui/`, TanStack, nuqs, Oxlint + Oxfmt only), Server (net/http ServeMux, ConnectRPC + Protobuf + Buf, pgx + sqlc + Goose, River, DragonflyDB, jwx, OpenTelemetry), Android (Compose, Metro, connect-kotlin, Keystore + Tink), Apple (SwiftUI + Observation, GRDB, connect-swift, Nuke, Tuist), Desktop (Rust + Slint in `apps/desktop`: connectrpc, openidconnect, keyring-core, velopack, rusqlite; ADR `apps/desktop/docs/adr/0001-rust-slint-desktop.md`). The per-platform tables and the explicit-rejections list are in the Library-First pages.

## UI: kit components only

Build every screen from the UI kit (`docs/content/ui-kit.md`, `ui-kit.yaml`): web `apps/web/shared/ui`, Android `core/ui` (`Aedst*`), Apple `AedstDesignSystem`, Desktop `aedst-ui`. Never write a raw `<button>`, `<input>`, `<select>`, `<textarea>`, `<label>`, `<form>`, `<table>`, `<dialog>` on web, never a raw Material 3 / SwiftUI control or `std-widgets` import in feature code (sole Desktop exception: `import { ListView }`, see `docs/content/desktop/slint-rules.md` M1), and never re-create a kit component by hand. If the kit lacks what you need, add it to the kit first (manifest, web, then the other platforms), not to the feature. Gate: `task check:ui-kit-only` (plus Oxlint `aedst/no-raw-elements` on web).

## Process rules

- **Versions**: latest stable, verified against the registry. Never invent or guess a version; if you cannot verify it, write `UNVERIFIED`.
- **Approved before first use is machine-enforced** (knip allowlist on Web; `go mod tidy` + golangci-lint `depguard` on Server). Adding to any allowlist requires updating the matching Library-First page in the same change.
- **Single entry point is `task`** (`mise.toml` pins toolchains). `task doctor` shows what this machine can verify; `task verify:<platform>` prints the exact commands; `task check` runs the cheap cross-platform checks.
- **Generated files are never hand-edited.** Design tokens come from `packages/design-tokens` (Style Dictionary); no color literals in hand-written UI code (`task check:colors`).
- **Language: English only** for rule docs, specs, code comments, commit messages and CI; Russian only in `docs/archive/` and locale resources (see CONVENTIONS.md, "Language policy").
- **File size**: keep hand-written files at or under 300 lines; over 500 fails `task check:file-size` (see CONVENTIONS.md).
- **i18n, one JSON format on every platform (mandatory)**: translations are shared JSON files (`packages/i18n/<module>/<locale>.json`) used by all apps, so a translation from one platform works on another; native catalogs are generated, never hand-edited ([rule](docs/content/i18n.md#one-json-translation-format-on-every-platform-mandatory)).
- **i18n**: strings live with their module; locales en, ru, tg, uz, ar (the same codes on every platform) must stay in parity (`task check:i18n`).
- **Honesty about verification** (frozen platforms get no new features until each has one green CI run):
<!-- status:start (generated from docs/agent/status.json by scripts/status-sync.mjs; do not edit) -->
Server and Web (profile Core) build and test locally and are the default working mode; `task` aggregates run Core only (`PROFILE=full` adds the rest). GitHub CI has never run green, and the server's integration tests (Postgres, River) have not run. Android, Apple and Desktop are frozen: Android compiles (2026-11-25) but `assembleDebug`, part of the tests and device runs are UNVERIFIED, Apple was never compiled, Desktop passes its gates on Windows only. Gateway is EXPERIMENTAL (off by default; compiled and tested on Windows only, 2026-11-28). Server-Rust (`apps/server-rust`, ADR-0027) is EXPERIMENTAL and was never compiled. Do not claim the frozen platforms build. Details and exit criteria: `docs/content/status.md`.
<!-- status:end -->
- **Docs are the source of truth**: when you change an architectural decision, update the Library-First page and the decisions page in the same change.

## Forbidden / do not re-propose (summary)

Full list with rationale: [docs/agent/rules.md](docs/agent/rules.md) and the platform decision pages.

- Server: `golang.org/x/image`, Redis (use DragonflyDB), Redlock, Apache Kafka/RabbitMQ (Redpanda is Deferred, not code yet), NATS anywhere except `internal/platform/natsbridge` (ADR-0021), a hand-built outbox, a second JWT library or JWT verification outside `internal/platform/auth` (ADR-0026), backend Rust without the ADR-0025 criteria (the full Rust backend `apps/server-rust` follows ADR-0027 instead), an ORM, chi or any third-party router, self-built identity features.
- Web: RxJS, the ESLint CLI/Prettier/Biome (ESLint plugins only inside Oxlint), a new third-party origin without a CSP update.
- Android: any DI other than Metro (Koin, Dagger), `security-crypto`, Retrofit, `tv-foundation` lists, a JDK other than 21.
- Apple: XcodeGen, SwiftData, swift-perception, a hand-written image loader, SwiftFormat/Periphery (nicklockwood).
- Desktop (`apps/desktop`): any language or UI toolkit other than Rust + Slint, FFI UI bindings, Tauri/WebView, a hand-written Connect or OIDC client, hand-mirrored DTOs, committed generated code, `unwrap()` and `unsafe`.
- Infrastructure as code: Terraform (use OpenTofu only).
- Kept by owner decision (do not propose replacing): Next.js for `app` and `marketing` (`admin` is a Vite SPA with TanStack Router and a Hono BFF), React Hook Form, the `cn` package, Goose, Rust + Slint on Desktop, Metro on Android.
