# Multi-stage build of the Rust backend (ADR-0027). Build context is the REPOSITORY ROOT, because build.rs runs
# `buf build` over apps/server/api/proto with apps/server's buf.yaml and buf.lock:
#   docker build -f apps/server-rust/deployments/docker/Dockerfile -t aedst-server-rust .
#
# The schema is not migrated by this image: apps/server's migration image (Goose) owns it for every backend profile.
#
# UNVERIFIED: never built (no Docker and no Rust toolchain where it was written); the server-rust-ci `image` job
# is its acceptance test. Tags: rust 1.100.1 = rust-toolchain.toml, buf 1.76.0 = mise.toml, Debian 13 (trixie)
# like apps/server's image; rust:1.100.1-slim-trixie and debian:trixie-slim exist on Docker Hub (checked 2026-12-07).
FROM bufbuild/buf:1.76.0 AS buf

FROM rust:1.100.1-slim-trixie AS build
COPY --from=buf /usr/local/bin/buf /usr/local/bin/buf
WORKDIR /src
# Only what the build reads: the proto module of apps/server and the crate itself.
COPY apps/server/api/proto apps/server/api/proto
COPY apps/server/buf.yaml apps/server/buf.lock apps/server/
COPY apps/server-rust apps/server-rust
WORKDIR /src/apps/server-rust
# --locked once Cargo.lock is committed (see server-rust-ci.yml); until then the build resolves afresh.
RUN if [ -f Cargo.lock ]; then locked=--locked; else locked=; fi \
 && cargo build --release $locked \
 && install -D target/release/aedst-server-rust /out/aedst-server-rust

# Runtime: slim Debian with CA certificates only (rustls verifies the identity provider and OTLP collector
# against the system roots). Non-root, no shell tooling beyond what slim ships: use `kubectl debug`.
FROM debian:trixie-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && groupadd --gid 65532 nonroot \
 && useradd --uid 65532 --gid 65532 --no-create-home --shell /usr/sbin/nologin nonroot
COPY --from=build /out/aedst-server-rust /aedst-server-rust

USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/aedst-server-rust"]
