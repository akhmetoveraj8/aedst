#!/usr/bin/env bash
# Report-only strict Clippy for a Rust project (default apps/desktop; also apps/gateway, apps/server-rust).
# Runs `cargo clippy` with the pedantic and nursery groups as WARNINGS on top of the curated deny set in the
# project's [workspace.lints] / [lints] (which stays the gate: task desktop:lint). It never fails the build:
# it prints the warnings grouped by lint so a finding can be fixed or promoted into the curated deny set
# (same change in all three Cargo.toml files, rule L1 of check-approved-crates.mjs).
# Generated code (Slint, connectrpc) is wrapped in #[allow(clippy::pedantic, clippy::nursery, ...)].
# Written 2026-12-07 without a Rust toolchain: never run (UNVERIFIED). Docs: docs/content/desktop/quality-tooling.md
#
# Usage: scripts/rust/clippy-strict.sh [apps/desktop|apps/gateway|apps/server-rust]
set -uo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
project="${1:-apps/desktop}"
case "$project" in
  apps/desktop | apps/gateway | apps/server-rust) ;;
  *) echo "clippy-strict: unknown project '$project'" >&2; exit 2 ;;
esac

command -v cargo >/dev/null 2>&1 || { echo "SKIPPED: cargo not installed (clippy-strict $project)"; exit 0; }

mkdir -p "$root/$project/target"
out="$root/$project/target/clippy-strict.txt"

workspace_flag=()
[ "$project" = "apps/desktop" ] && workspace_flag=(--workspace)

(
  cd "$root/$project" &&
    cargo clippy "${workspace_flag[@]}" --all-targets -- \
      -W clippy::pedantic -W clippy::nursery
) >"$out" 2>&1
status=$?

echo "== clippy-strict $project: findings by lint (report only; full output in $out) =="
# Every Clippy diagnostic ends with a help link to its lint: rust-clippy/.../index.html#<lint_name>.
grep -oE 'index\.html#[a-z0-9_]+' "$out" | sed 's/index\.html#/clippy::/' | sort | uniq -c | sort -rn || true
if [ "$status" -ne 0 ]; then
  echo "NOTE: cargo clippy exited $status (a curated deny lint or a compile error); task desktop:lint is the gate."
fi
exit 0
