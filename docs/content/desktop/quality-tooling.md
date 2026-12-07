---
title: "Desktop: quality tooling (Rust + Slint)"
description: "apps/desktop: which Rust and Slint quality tools run as gates, which run as manual or nightly reports, how each is pinned and invoked, and what is still UNVERIFIED."
---

# Desktop: quality tooling (Rust + Slint)

Owner request of 2026-12-07: senior-level quality tooling for `apps/desktop`, documented. This page is the map; commands live in [`apps/desktop/Taskfile.yml`](../../../apps/desktop/Taskfile.yml) (run as `task desktop:<name>` from the repo root) and tool versions in [`apps/desktop/mise.toml`](../../../apps/desktop/mise.toml).

> **Verification status: UNVERIFIED.** Written on 2026-12-07 on a machine without cargo. No task, script, lint setting or config on this page has been run. Desktop is frozen ([status](/status)): do not claim any of it passes. Every task prints `SKIPPED` when its tool is missing, so `task` never fails for lack of a tool.

## Gates and reports

**Gates** are fast and deterministic: they fail the build. **Reports** are slow, need the nightly toolchain, need hand-written harnesses, or produce numbers to read rather than a pass/fail. Reports never join `desktop:check`.

| Tool | Kind | Task | Notes |
|---|---|---|---|
| rustfmt | Gate | `desktop:lint` (`cargo fmt --check`) | `apps/desktop/rustfmt.toml`: stable options only |
| Clippy, curated deny set | Gate | `desktop:lint` (`clippy --workspace --all-targets -D warnings`) | `[workspace.lints]` in `Cargo.toml`, see below |
| cargo-deny | Gate | `desktop:deny` | licences, advisories, bans (incl. `openssl`, `native-tls`), sources |
| cargo-audit | Gate | `desktop:audit` | RustSec; ignores exactly the IDs `deny.toml` ignores (read from it) |
| cargo-machete | Gate | `desktop:machete` | unused deps per member crate; false positive: `[package.metadata.cargo-machete] ignored` |
| cargo-nextest | Gate | `desktop:nextest` | process per test (suits Slint's per-thread testing backend), then `cargo test --doc` |
| All gates | | `desktop:check` | lint, deny, audit, machete, nextest in order |
| Clippy pedantic + nursery | Report | `desktop:clippy-strict` | `scripts/rust/clippy-strict.sh`; warnings grouped by lint, exit 0 |
| cargo-llvm-cov | Report | `desktop:coverage` | `target/lcov.info`; needs `rustup component add llvm-tools-preview` |
| cargo-mutants | Report (nightly job) | `desktop:mutants` | `PACKAGE=<crate>` to narrow; uses nextest |
| cargo-vet | Report | `desktop:vet` | SKIPPED until `supply-chain/` exists (owner decision) |
| cargo-geiger | Report | `desktop:geiger` | unsafe usage in the dependency tree of `aedst-desktop` |
| cargo-bloat, cargo-llvm-lines | Report | `desktop:bloat` | release binary size by crate; generic instantiation volume |
| cargo-udeps | Report (nightly toolchain) | `desktop:udeps` | compiler-accurate unused deps, complements machete |
| Miri | Report (nightly toolchain) | `desktop:miri` | only `PURE_CRATES` (no FFI): `aedst-common aedst-navigation` |
| ASan / TSan | Report (nightly, Linux) | `desktop:sanitize` | `SANITIZER=thread` for TSan; `-Zbuild-std`, needs `rust-src` |
| cargo-fuzz | Report (nightly toolchain) | `desktop:fuzz` | SKIPPED until a `fuzz/` crate exists |
| proptest | Test (in the gates) | `cargo test` / nextest | already a dev-dependency and used |
| Kani | Not wired | none | needs `#[kani::proof]` harnesses; none exist |
| cargo-semver-checks | Not applicable | none | every crate is `publish = false`; there is no public API to keep stable |
| flamegraph, samply, Tracy, dhat, heaptrack, criterion, divan | Profiling / benches | manual, below | no bench or profiling dependency added |
| slint-lsp, slint-viewer | Editor / preview | `desktop:slint-view` | same version as `slint` |
| Slint testing backend, AccessKit | Test (in the gates) | `cargo test` | `aedst-ui/tests/*.rs`, `aedst-desktop/src/ui_tests.rs` |

CI (`desktop-ci.yml`) still runs only fmt, clippy, test, build and cargo-deny; wiring `desktop:check` and a nightly report job into CI is a follow-up, to be done once the workflow has its first green run.

## Versions and pinning

Cargo tools are pinned in `apps/desktop/mise.toml` with the `cargo:` backend (`mise install` from `apps/desktop`); the repo-root `mise.toml` does not list them so contributors without Rust are not forced to build them. CI keeps its own `CARGO_DENY_VERSION`; keep the two equal. Every version below is the crates.io `max_stable_version` checked on 2026-12-07.

| Tool | Version | Tool | Version |
|---|---|---|---|
| cargo-deny | 0.22.3 (CI pin moved from 0.20.2 in the same week) | cargo-audit | 0.23.0 |
| cargo-machete | 0.10.1 | cargo-nextest | 0.9.152 |
| cargo-llvm-cov | 0.9.4 | cargo-vet | 0.10.3 |
| cargo-semver-checks | 0.52.0 (not used) | cargo-mutants | 27.1.0 |
| cargo-bloat | 0.12.1 | cargo-llvm-lines | 0.4.48 |
| cargo-geiger | 0.14.0 | cargo-udeps | 0.1.61 |
| cargo-fuzz | 0.13.2 | flamegraph | 0.6.15 |
| samply | 0.13.1 | kani-verifier | 0.68.0 (not pinned, not wired) |
| slint-lsp, slint-viewer | 1.19.1 | i-slint-backend-testing | `=1.19.1` (already a dev-dependency) |
| criterion | 0.8.2 (not added) | divan | 0.1.21 (not added) |
| dhat | 0.3.3 (not added) | tracing-tracy | 0.12.0 (not added) |

Not crates, so UNVERIFIED here: the nightly toolchain date for Miri, sanitizers, udeps and fuzz (use `+nightly`; pin a dated nightly before a CI job uses it), the Tracy profiler GUI version (it must match the protocol of `tracing-tracy`'s `tracy-client`), heaptrack (a Linux package).

## Clippy and rustc lints

The curated deny set lives in `[workspace.lints]` of `apps/desktop/Cargo.toml` and must have the same levels in `apps/gateway` and `apps/server-rust` (rule L1 of `scripts/rust/check-approved-crates.mjs`; the two documented differences are `unsafe_code` and `clippy::panic`, see [boundaries](/desktop/boundaries)). On 2026-12-07 all three gained the restriction lints `dbg_macro`, `todo`, `unimplemented`, `exit` and `mem_forget` at `deny`; a source search found no use of any of them.

- `unsafe_code` stays `deny`, not `forbid`, on Desktop: Slint-generated code carries `#[allow(unsafe_code)]`, which `forbid` would overrule.
- Pedantic and nursery are **not** in the deny set: they change between Clippy releases and include opinionated lints. `desktop:clippy-strict` reports them; a lint the team agrees on is promoted into `[workspace.lints]` of all three apps in one change.
- Generated code (Slint `include_modules!`, connectrpc `include_generated!`) sits in a module wrapped in `#[allow(clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction, missing_docs, missing_debug_implementations, unreachable_pub, unused_qualifications, ...)]` so the strict report shows only our code.
- `clippy.toml`: `allow-unwrap-in-tests`, `allow-expect-in-tests`.

## Miri, sanitizers, fuzzing, property tests, Kani

- **Miri** runs only crates without FFI: Slint, SQLite (`rusqlite` bundled C), OS keychains and TLS cannot run under Miri. Desktop code has no `unsafe`, so Miri here checks dependencies' unsafe code on our pure paths. Extend `PURE_CRATES` when a crate is proven FFI-free.
- **Sanitizers** (`-Zsanitizer=address|thread`, nightly, Linux x86_64) cover the same crates; ASan also catches C memory errors in bundled SQLite if `aedst-persistence` is added (expect a slow run).
- **Fuzzing**: candidates are the parsers that take untrusted input: the update manifest and hex codec (`aedst-update`), the OIDC loopback callback parser (`aedst-oidc`), deep links (`aedst-navigation`). Pattern: `cargo +nightly fuzz init` creates `apps/desktop/fuzz/` (its own crate, excluded from the workspace), one target per parser calling the public parse function. Adding it needs the `libfuzzer-sys` crate in that crate: approve it first ([add-dependency](/library-first/desktop)).
- **proptest** is already approved and used; prefer it for invariants of pure domain code before reaching for a fuzzer.
- **Kani** (`cargo install --locked kani-verifier`, then `cargo kani setup`, which downloads its own toolchain) proves properties of small pure functions with `#[cfg(kani)]` harnesses. Worth it only for arithmetic or state-machine code with a clear spec (outbox backoff, version window); none written yet.

## Benchmarks and profiling

No benchmark or profiler crate is a dependency today. When one is needed, add it as a **dev-dependency** of the crate measured, with the `add-dependency` skill (approved-crates.txt and the [Library-First page](/library-first/desktop) in the same change):

- **divan** (simpler API, allocation counting) or **criterion** (statistics, HTML reports): pick one per workspace, not both. Benches go in `crates/<crate>/benches/<subject>.rs` with `harness = false`.
- **flamegraph** (`cargo flamegraph -p aedst-desktop`, perf on Linux, needs admin rights for DTrace/ETW on Windows) and **samply** (`samply record target/release/aedst-desktop`, opens the Firefox Profiler). Keep symbols: `CARGO_PROFILE_RELEASE_DEBUG=true` for the profiling build instead of changing `[profile.release]`.
- **Tracy** through `tracing-tracy`: a `tracing` layer behind a Cargo feature (off by default, never in a release build) so spans of the runtime and UI-thread callbacks show on a timeline.
- **dhat** (heap profiling via a global allocator in a test or example, behind a feature) or **heaptrack** on Linux (no code change).

## Slint tooling

- **slint-lsp**: the language server for `.slint` (completion, diagnostics, live preview) used by the VS Code extension or any LSP editor. Library paths: map `@aedst-ui` to `crates/aedst-ui/ui/lib.slint` in the editor settings, as the `build.rs` files do.
- **slint-viewer**: `task desktop:slint-view` opens the kit gallery (`crates/aedst-ui/ui/gallery.slint`) with `--auto-reload`; `FILE=crates/<crate>/ui/<view>.slint` previews another file. Flag spelling (`-L name=path`) is UNVERIFIED for 1.19.1.
- **SLINT_DEBUG_PERFORMANCE**: `SLINT_DEBUG_PERFORMANCE=refresh_full_speed,overlay` (or `console`) shows frame timing; `SLINT_SLOW_ANIMATIONS=<factor>` slows animations ([slint-rules](/desktop/slint-rules) P6). Measure before and after any UI performance change.
- **Testing backend**: `i-slint-backend-testing` `=1.19.1`, pinned with `slint`. Tests call `init_no_event_loop()`, find elements with `ElementHandle::find_by_accessible_label` (or by element type) and send keys with `Window::dispatch_event`. Copy `crates/aedst-ui/tests/support/mod.rs` and an existing file such as `components.rs` for a new UI test; debug builds keep element debug info for it (`aedst-ui/build.rs`).

## Accessibility (AccessKit)

The `accessibility` feature of `slint` (rule R5) exposes the element tree through AccessKit to UI Automation (Windows) and AT-SPI (Linux). There is **no static gate** that scans `.slint` files for missing `accessible-role` / `accessible-label`. The check is behavioural: `crates/aedst-ui/tests/a11y.rs` and the other UI tests find every interactive element by its accessible label and assert its `AccessibleRole`, so an element without a label or with the wrong role fails `cargo test`. Every new kit component gets such a test. A screen-reader pass (Narrator, Orca) is manual and has not been done (see [decisions](/decisions/desktop)).

## Owner decisions needed

1. Accept `cargo vet init` (creates `supply-chain/`, chooses which audit sets to import).
2. Pick one benchmark crate (divan or criterion) and whether Tracy/dhat may be optional dev features.
3. Approve `libfuzzer-sys` for a `fuzz/` crate and which parsers get targets first.
4. Whether `desktop:check` and a nightly report job go into `desktop-ci.yml` after its first green run.
