#!/usr/bin/env bash
# Prints the goose migration directories (one schema each) in apply order, one per line:
# `platform` first (it owns the functions and tables other schemas use), then every other
# directory under migrations/ in alphabetical order. --reverse prints the rollback order.
#
# The order is derived, never hand-maintained: a new module adds migrations/<name>/ and
# nothing else. It is only correct because schemas do not reference each other (apart from
# platform), which architecturetest/migration_modules_test.go enforces.
#
# Used by `task migrate`, `task migrate:down` and scripts/lint-migrations.sh; the Helm
# migration Job computes the same order inside the migrate image (migration-job.yaml).
set -euo pipefail

cd "$(dirname "$0")/../migrations"
order() {
  if [ -d platform ]; then echo platform; fi
  for d in */; do
    d="${d%/}"
    if [ "$d" != platform ]; then echo "$d"; fi
  done | LC_ALL=C sort
}

case "${1:-}" in
  "") order ;;
  --reverse) order | awk '{ l[NR] = $0 } END { for (i = NR; i > 0; i--) print l[i] }' ;;
  *) echo "usage: $0 [--reverse]" >&2; exit 2 ;;
esac
