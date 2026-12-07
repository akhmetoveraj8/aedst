#!/usr/bin/env bash
# Uploads every dSYM under <path> to Sentry so crash reports are symbolicated.
# Debug files are matched by their UUID (debug id), so no release name is
# needed here; the app reports release "<bundle id>@<version>+<build>" itself
# (Core/AedstTelemetry/TelemetryConfiguration.swift).
#
# Usage: SENTRY_AUTH_TOKEN=... SENTRY_ORG=... SENTRY_PROJECT=... scripts/upload-dsyms.sh <path>
#   <path>: an .xcarchive (Products + dSYMs) or a DerivedData Build/Products directory.
# Called by .github/workflows/apple-ci.yml (main pushes) and meant for
# apple-release.yml right after `xcodebuild archive`.
set -euo pipefail

: "${SENTRY_AUTH_TOKEN:?SENTRY_AUTH_TOKEN is required}"
: "${SENTRY_ORG:?SENTRY_ORG is required}"
: "${SENTRY_PROJECT:?SENTRY_PROJECT is required}"
search_path="${1:?usage: upload-dsyms.sh <path>}"

# sentry-cli 3.8.3 = latest stable, verified 2026-12-07 (git ls-remote --tags; GitHub releases API).
SENTRY_CLI_VERSION="${SENTRY_CLI_VERSION:-3.8.3}"
# SHA-256 of sentry-cli-Darwin-universal for the pinned version (GitHub release asset digest; for 3.8.3 NOT yet confirmed by hashing
# the downloaded file, UNVERIFIED locally). Bumping SENTRY_CLI_VERSION requires bumping this value too; an override without
# SENTRY_CLI_SHA256 fails closed.
if [ "$SENTRY_CLI_VERSION" = "3.8.3" ]; then
  SENTRY_CLI_SHA256="${SENTRY_CLI_SHA256:-c3644246e3d1dd8115921ecf439168d486b5fd945f3f0f44377288936fb13fa6}"
else
  SENTRY_CLI_SHA256="${SENTRY_CLI_SHA256:?SENTRY_CLI_VERSION override needs a matching SENTRY_CLI_SHA256}"
fi
bin="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/sentry-cli-${SENTRY_CLI_VERSION}"
if [ ! -x "$bin" ]; then
  curl -sSfL -o "$bin" \
    "https://github.com/getsentry/sentry-cli/releases/download/${SENTRY_CLI_VERSION}/sentry-cli-Darwin-universal"
  echo "${SENTRY_CLI_SHA256}  ${bin}" | shasum -a 256 -c - || { rm -f "$bin"; exit 1; }
  chmod +x "$bin"
fi

"$bin" debug-files upload \
  --include-sources \
  --org "$SENTRY_ORG" \
  --project "$SENTRY_PROJECT" \
  "$search_path"
