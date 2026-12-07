---
title: Quality tooling (Go server)
description: Every static, dynamic and performance tool that runs on apps/server, which ones gate the build, which ones only report, and why some popular tools are not used.
---

# Quality tooling (Go server)

All commands run from `apps/server` (`task <name>`), or as `task server:<name>` from the repo root. `task check` is the fast gate CI runs on every job; `task check:full` adds Docker-dependent gates.

## Gates (fail the build)

| Concern | Tool | Task | Notes |
|---|---|---|---|
| Formatting, imports | gofumpt, goimports (golangci formatters, local prefix `github.com/aedst/server`) | `task fmt`, `task lint` | |
| Static analysis | golangci-lint 2 (`.golangci.yml`) | `task lint` | linter list below |
| Rules actually fire | negative self-test on bad fixtures (`scripts/lint-selftest.sh`, `scripts/sqlc-selftest.sh`) | `task lint:selftest` | runs with `--uniq-by-line=false`, so a second linter on the same line cannot hide the expected one |
| Module and layer boundaries | `architecturetest` | `task arch` | |
| Known vulnerabilities | govulncheck | `task vuln` | reachable-code analysis, not a version list |
| SAST | gosec (inside golangci-lint) | `task lint` | G104 is errcheck's job |
| Unit tests | `go test` | `task test` | |
| Data races | `go test -race` | `task test:race`, CI | needs cgo (a C toolchain); not available on a `CGO_ENABLED=0` machine |
| Integration | Testcontainers for Go (real Postgres, River) | `task test:integration` | needs Docker or `AEDST_TEST_DATABASE_URL` |
| Fuzzing | native `go test -fuzz` of every `FuzzX` (parsers of attacker bytes) | `task fuzz` (3 s per target, in `check`), `task fuzz:long` (nightly) | corpora in `testdata/fuzz` |
| Benchmarks | `testing.B.Loop` + benchstat | `task bench`, `task bench:check` | fails on a significant allocs/op regression over 5 %; ns/op is printed, never gated (too noisy on shared runners) |
| Mutation testing | gremlins | `task mutation` (nightly) | efficacy and coverage floors per package |
| Migrations | squawk | `task lint:migrations` | |

### golangci-lint linters

`default: standard` (errcheck, govet, ineffassign, staticcheck, unused) plus:

| Group | Linters |
|---|---|
| Bugs | bodyclose, contextcheck, errorlint, nilerr, noctx, sqlclosecheck, rowserrcheck, wrapcheck, exhaustive, spancheck, nilnil, durationcheck, makezero, errchkjson, musttag, asasalint, reassign, recvcheck, containedctx, fatcontext, gocheckcompilerdirectives, protogetter, wastedassign, unparam |
| Security | gosec, bidichk, asciicheck |
| Performance | perfsprint, prealloc, mirror, unconvert, gocritic `performance` tag |
| Modern Go | modernize, exptostd, usestdlibvars |
| Project rules | depguard (one library per concern, module boundaries), forbidigo (`time.Now` in modules, `ctx.Value` in domain, stdlib log, `http.DefaultClient`), sloglint |
| Tests | thelper, tparallel |
| Review cost | gocritic `diagnostic` and `style`, revive (explicit rule list), gocognit (30), nestif (6), nakedret (none allowed), predeclared, dupword, errname, iface (`identical`), nolintlint (specific linter and a reason required) |

`govet` runs with every analyzer except `fieldalignment` and `shadow`. Both are reports, not gates: field reordering helps only structs held in large slices, and `shadow` flags every inner `err :=`.

Turned off on purpose, with the reason in `.golangci.yml`: canonicalheader (`Header.Get/Set` canonicalize anyway, and its suggestions contradict `net/textproto`), embeddedstructfieldcheck (layout, not a bug), copyloopvar and intrange (modernize reports the same), dupl (parallel sqlc adapters and table tests), and the style-only linters gochecknoglobals, varnamelen, exhaustruct, wsl and lll. gocritic `hugeParam`, `rangeValCopy` and `httpNoBody` are also off: copy cost is measured by benchmarks, not guessed per parameter.

## Reports (never fail the build)

Each has a false-positive rate that needs a human. Versions are pinned in the Taskfile and run with `go run`, so nothing is added to `go.mod`.

| Task | Tool | Read it as |
|---|---|---|
| `task analyze:nilaway` | NilAway (Uber), inter-procedural nil flow | a list of nil paths to review; fix the real ones, or make the non-nil invariant explicit in the code |
| `task analyze:deadcode` | `golang.org/x/tools/cmd/deadcode -test` | unreachable functions; helpers used only by build-tagged integration tests appear here and stay |
| `task analyze:fieldalignment` | govet fieldalignment | reorder fields only for structs held in large slices, caches or hot channels |
| `task analyze:escape PKG=./internal/... LEVEL=-m=2` | compiler escape analysis (`-gcflags=-m`) | what moves to the heap on a hot path; pair with `task bench` before and after a change |

## Profiling and load

| Need | Tool | How |
|---|---|---|
| CPU, heap, goroutine, block and mutex profiles of a running server | `net/http/pprof` | `AEDST_PPROF_ENABLED=true` (served on the metrics listener, never the public port; reach it by port-forward), then `go tool pprof` |
| Continuous profiling in production | Grafana Pyroscope SDK (`internal/platform/observability`) | `AEDST_PROFILING_ENABLED=true` ([config](/server/config)) |
| Profile-guided optimization | PGO from a k6 or benchmark profile | `task pgo`, [profiling and PGO](/engineering/profiling-pgo) |
| Load and stress | k6 (`test/load/api.js`, thresholds pass or fail) | `task load SCENARIO=smoke\|load\|stress`, `task loadtest:pgbouncer` |

### Considered and not added

| Tool | Why not |
|---|---|
| staticcheck standalone | already runs inside golangci-lint at the same version line; a second run adds time, not checks |
| fgprof | wall-clock profiling would add a dependency to the binary; pprof (on-CPU, block, mutex) plus Pyroscope cover the questions it answers here |
| vegeta | k6 already covers constant-rate load with pass/fail thresholds; two load tools would mean two sets of scenarios |

## Open findings

The first NilAway run (2026-12-07) reported 27 possible nil paths, for example `internal/modules/webhooks/infrastructure/secretbox/secretbox.go:72`. None has been triaged yet.
