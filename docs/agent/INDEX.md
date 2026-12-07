# Agent index: read the least that applies

Start here. Open only the rows for the platform and task at hand; do not read the whole docs tree.

**Core first: Server (backend) and Web first.** Build and verify every feature on Server + Web before any other platform; Android, Apple, Desktop and Gateway follow only after Core is green ([rule](rules.md#core-first)).

## Always (small)

| File | Why |
|---|---|
| [`AGENTS.md`](../../AGENTS.md) | The one rule and the process rules (under 80 lines) |
| [`CONVENTIONS.md`](../../CONVENTIONS.md) | Naming summary, file-size policy, review checklist (under 8 KB) |
| [`quality-bar.md`](quality-bar.md) | Senior-level bar on every code task: modern language features of the pinned toolchain, API design, security, performance (short form of `docs/content/engineering/`) |

New to the repo? [Start here](../content/start-here.md) is the 15-minute map of the whole template and the [glossary](../content/glossary.md) defines every term. Solo builder: the [indie quickstart](../content/indie-quickstart.md) goes from clone to a running Core app in five commands.

## By platform (open only yours)

Decision pages are long (server.md is ~70 KB): scan your section of the generated [decisions digest](decisions-digest.md) and open only the matching rows by line.

| Platform | Naming rules | Approved stack | Decisions (why, revisit when) | App rules |
|---|---|---|---|---|
| Web (router: which project owns what) | [conventions/web.md](conventions/web.md) | [library-first/web](../content/library-first/web.md) | [decisions/web](../content/decisions/web.md) | [`apps/web/AGENTS.md`](../../apps/web/AGENTS.md), [web/projects](../content/web/projects.md) |
| Web-app (signed-in product) | [conventions/web.md](conventions/web.md) | [library-first/web](../content/library-first/web.md) | [decisions/web](../content/decisions/web.md) | [`apps/web/app/AGENTS.md`](../../apps/web/app/AGENTS.md) |
| Web-admin (staff panel) | [conventions/web.md](conventions/web.md) | [library-first/web](../content/library-first/web.md) | [decisions/web](../content/decisions/web.md) | [`apps/web/admin/AGENTS.md`](../../apps/web/admin/AGENTS.md) |
| Web-marketing (site) | [conventions/web.md](conventions/web.md) | [library-first/web](../content/library-first/web.md) | [decisions/web](../content/decisions/web.md) | [`apps/web/marketing/AGENTS.md`](../../apps/web/marketing/AGENTS.md) |
| Server | [conventions/server.md](conventions/server.md) | [library-first/server](../content/library-first/server.md) | [decisions/server](../content/decisions/server.md), `apps/server/docs/adr/` | [`apps/server/AGENTS.md`](../../apps/server/AGENTS.md) |
| Android | [conventions/android.md](conventions/android.md) | [library-first/android](../content/library-first/android.md) | [decisions/android](../content/decisions/android.md) | [`apps/android/AGENTS.md`](../../apps/android/AGENTS.md) |
| Apple | [conventions/apple.md](conventions/apple.md) | [library-first/apple](../content/library-first/apple.md) | [decisions/apple](../content/decisions/apple.md) | [`apps/apple/AGENTS.md`](../../apps/apple/AGENTS.md) |
| Gateway (Rust realtime WebSocket gateway, `apps/gateway`; EXPERIMENTAL, off by default; status in `docs/agent/status.json`) | [conventions/gateway.md](conventions/gateway.md) (`rustfmt` + clippy defaults) | [library-first/gateway](../content/library-first/gateway.md) | [ADR-0021](../../apps/server/docs/adr/0021-nats-jetstream-and-rust-gateway.md) | [`apps/gateway/AGENTS.md`](../../apps/gateway/AGENTS.md) |
| Server-Rust (full Rust backend, `apps/server-rust`; EXPERIMENTAL, never compiled; Go stays the reference) | [conventions/gateway.md](conventions/gateway.md) (`rustfmt` + clippy defaults) | [library-first/server-rust](../content/library-first/server-rust.md) | [ADR-0027](../../apps/server/docs/adr/0027-backend-profiles-go-hybrid-rust.md) | [`apps/server-rust/AGENTS.md`](../../apps/server-rust/AGENTS.md) |
| Desktop (Rust + Slint, `apps/desktop`; frozen, see status) | [conventions/desktop.md](conventions/desktop.md) (`rustfmt` + clippy defaults) | [library-first/desktop](../content/library-first/desktop.md) | [decisions/desktop](../content/decisions/desktop.md), `apps/desktop/docs/adr/` | [`apps/desktop/AGENTS.md`](../../apps/desktop/AGENTS.md) |

Web is a workspace of four directories (`shared`, `app`, `admin`, `marketing`): start at `apps/web/AGENTS.md`, pick ONE project, then read that project's `AGENTS.md`. Each app has a situational `AGENTS.md` (the web, Android, Apple and Desktop ones stay at 80 lines or fewer, plus Next.js's generated block on web): "when you add a form / screen / RPC call / string / setting / offline write, use X, copy file Y, test Z, run gate W". Read it before touching that app; `README.md`, `CONTRIBUTING.md` and `CODING_STANDARDS.md` of an app are background, not the entry point.

## By task

| Task | Read |
|---|---|
| Adding a dependency or writing a new utility | [library-first/general](../content/library-first/general.md) (order of preference, version policy, rejections, Definition of Done), then the platform stack page |
| Proposing an architectural change | [decisions digest](decisions-digest.md) (one line per decision, with file:line), then only the matching rows; do not re-propose recorded items |
| Naming a file/type/resource | The platform file in `conventions/`; linter shapes in [conventions/tooling.md](conventions/tooling.md) |
| UI component or color | [ui-kit](../content/ui-kit.md) (parity matrix, generated tokens) and `ui-kit.yaml` (the component manifest: add a component there first; `task check:ui-kit`); never hand-edit generated token files. Component reference: one generated page per component under `docs/content/ui-kit/components/` (API and example per platform); a new component = manifest entry first, then implement, then `task docs:ui-kit` |
| User-facing strings | [i18n](../content/i18n.md) (one shared JSON format on every platform, locales en/ru/tg/uz/ar, key mapping, parity script) |
| A file grows past 300 lines | Split it; see "File size" in [`CONVENTIONS.md`](../../CONVENTIONS.md) |
| First push, cloning the template, GitHub-side settings and secrets | [github-setup.md](github-setup.md) |
| Adding a feature module (new vertical slice on all platforms) | [new-module.md](new-module.md): `task new:module -- NAME=<id>` |
| The same feature on all four clients (eight steps, file per platform, web ui/lib mapping, unknown-enum and list-query rules) | [client-recipe](../content/client-recipe.md); reference behaviour spec: [features/tasks](../content/features/tasks.md) |
| Which web project a change belongs in (app / admin / marketing / shared), dependency direction, auth between app and admin | [web/projects](../content/web/projects.md) |
| SEO, GEO (AI crawlers, llms.txt, JSON-LD, canonical) of the web app | [web/seo-geo](../content/web/seo-geo.md) |
| Deploying a web project (container, Helm, Sentry source maps, Vercel alternative) | [web/deployment](../content/web/deployment.md) |
| Designing or changing an API (proto service, RPC, message, event, webhook, plain HTTP endpoint) | [engineering/api-design](../content/engineering/api-design.md), then the `api-design` skill |
| Security-sensitive code (auth, input, uploads, outbound calls, logging, headers) | [engineering/security](../content/engineering/security.md) (roadmap.sh API security checklist mapped to the gates) |
| Writing any code an agent could get wrong (input, commands, HTML, SQL, TLS, secrets, dependencies) | [engineering/ai-safe-code](../content/engineering/ai-safe-code.md) (refused patterns, waivers, checklist) |
| Choosing a database, cache, queue, search or vector engine, media codec, SFU, proxy or any new infrastructure product; deciding when to move to the next one | [engineering/technology-selection](../content/engineering/technology-selection.mdx) (priority order, native-first rule, scale ladder), then only the scenario page you need |
| Performance or scaling work, a hot path, a new list or a heavier page | [engineering/performance](../content/engineering/performance.md) (CI budgets, frontend and backend rules) |
| Which language features and idioms to use for the pinned toolchain | [engineering/modern-language](../content/engineering/modern-language.md) |
| What a module owns, its API reference and OpenAPI document | `docs/content/modules/<module>/` ([index](../content/modules/index.md)): `index.md` overview, `api.md` generated by `task docs:api`; OpenAPI in `docs/public/openapi/` (`task server:gen:openapi`) |
| Where code goes: module, then feature (the same on all five platforms) | [architecture/modules-and-features](../content/architecture/modules-and-features.md) |
| Which roadmap.sh item (frontend or backend performance, SEO, API design) has a rule, a gate, or a gap | [engineering/checklists](../content/engineering/checklists.md) |
| Any UI: labels, keyboard, contrast, motion, right-to-left (WCAG 2.2 AA) | [engineering/accessibility](../content/engineering/accessibility.md) |
| Indexing, SEO and budgets per web project (marketing maximum SEO, admin never indexed) | [web/seo-by-project](../content/web/seo-by-project.md) |
| Claiming something works | [Platform status](../content/status.md): what has actually been built and run |
| Full rules text and forbidden list | [rules.md](rules.md) |

## Commands (single entry point: `task`)

`task --list`, `task doctor` (what this machine can verify), `task verify:<platform>` (exact commands), **`task check:changed`** (the inner loop: only the checks the changed files touch, seconds; run it after every change), `task check` (the whole-tree gate CI runs: naming, file size, colors, i18n, boundaries, knip, migrations, tokens).

## Claude Code layer

`.claude/settings.json` denies destructive commands and `.env` access (Read, Edit and the common Bash readers), asks before git history changes, injects the verification status from `docs/agent/status.json` at SessionStart and says when `task` or `lefthook` is missing (`AEDST_SESSION_START=off` silences it), refuses edits to generated files, lock files, real `.env` files and the gate's own files and refuses bulk git staging in the shared tree (PreToolUse, for Bash and PowerShell alike, paths normalised and case-insensitive), formats edited files by app and records every file a tool or shell command changed (PostToolUse), and runs `check-changed` on exactly those files before a session stops (Stop; `AEDST_STOP_GATE=off` skips it, `AEDST_STOP_GATE_TIMEOUT` caps it). `apps/server/.claude/settings.json` mirrors the root settings. Scripts are in `.claude/hooks/`; `task check:hooks` smoke-tests them. These hooks are speed bumps for an agent; the protection that holds is CODEOWNERS plus the ruleset on `main` (`scripts/github/apply-protection.sh`). Hook changes are human-maintained: a proposed change waits in `.claude/proposed/*.patch` for `git apply`.

Skills (`.claude/skills/`): `write-spec` (spec, approval gate, Definition of Done), `new-module`, `client-recipe`, `add-dependency`, `api-design` (contract-first API work), `quality-pass` (self-review against the quality bar before "done"), `verify-status`, `review-platform`. Review subagents that never edit files (`.claude/agents/`): `server-`, `web-`, `android-`, `apple-`, `desktop-`, `gateway-reviewer`; each applies `docs/agent/review/<platform>.md`, the same file CI uses.

## Do not read

`docs/archive/` is historical material (an original brief, partly in Russian) and is not a source of requirements. Do not read it for tasks.
