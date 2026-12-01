#!/usr/bin/env bash
# Persists BuildKit Cargo cache mounts across ephemeral CI runners via a POSIX tar archive
# (preserving nanosecond mtimes so Cargo keeps dependency fingerprints fresh across runs).
# Usage:
#   scripts/docker-cargo-cache.sh env-key [DOCKERFILE]
#   scripts/docker-cargo-cache.sh inject BUILDER ARCHIVE
#   scripts/docker-cargo-cache.sh extract BUILDER OUT_DIR ARCHIVE_NAME
set -euo pipefail

cmd=${1:-}
case "$cmd" in
  env-key)
    dockerfile=${2:-Dockerfile}
    if ! tr -d '\r' <"$dockerfile" | grep -q '^WORKDIR /app$'; then
      echo "FAIL: expected 'WORKDIR /app' marker in $dockerfile" >&2
      exit 1
    fi
    # Hash the builder setup up to WORKDIR /app (base image tag, apt packages, GGML_NATIVE),
    # ignoring comments and blank lines, so runtime-stage edits keep the Cargo cache while a
    # Rust or native-toolchain bump starts a fresh one.
    tr -d '\r' <"$dockerfile" \
      | sed '/^WORKDIR \/app$/q' \
      | grep -v -E '^[[:space:]]*(#|$)' \
      | sha256sum \
      | cut -c1-12
    ;;

  inject)
    builder=${2:?usage: $0 inject BUILDER ARCHIVE}
    archive=${3:?usage: $0 inject BUILDER ARCHIVE}
    if [ ! -f "$archive" ]; then
      echo "docker-cargo-cache: no archive at $archive; starting with empty cache mounts"
      exit 0
    fi
    ctx_dir=$(dirname "$archive")
    archive_name=$(basename "$archive")
    stamp=$(date +%s%N)
    # Never pass --no-cache here: BuildKit's --no-cache also resets --mount=type=cache volumes.
    # Bust only the RUN step's layer cache via ARG STAMP so the named cache mounts stay shared.
    docker buildx build \
      --builder "$builder" \
      --platform linux/amd64 \
      --progress=plain \
      --output=type=cacheonly \
      --build-arg "ARCHIVE=$archive_name" \
      --build-arg "STAMP=$stamp" \
      -f - "$ctx_dir" <<'EOF'
# syntax=docker/dockerfile:1
FROM debian:trixie-slim
ARG ARCHIVE
ARG STAMP
RUN --mount=type=bind,source=.,target=/in \
    --mount=type=cache,id=adventofhell-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=adventofhell-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=adventofhell-cargo-target,target=/app/target \
    echo "docker-cargo-cache: injecting /in/${ARCHIVE} (${STAMP})" \
    && tar -xf "/in/${ARCHIVE}" -C /
EOF
    ;;

  extract)
    builder=${2:?usage: $0 extract BUILDER OUT_DIR ARCHIVE_NAME}
    out_dir=${3:?usage: $0 extract BUILDER OUT_DIR ARCHIVE_NAME}
    archive_name=${4:?usage: $0 extract BUILDER OUT_DIR ARCHIVE_NAME}
    mkdir -p "$out_dir"
    stamp=$(date +%s%N)
    # Never pass --no-cache here: BuildKit's --no-cache also resets --mount=type=cache volumes.
    docker buildx build \
      --builder "$builder" \
      --platform linux/amd64 \
      --progress=plain \
      --output="type=local,dest=$out_dir" \
      --build-arg "ARCHIVE=$archive_name" \
      --build-arg "STAMP=$stamp" \
      -f - "$out_dir" <<'EOF'
# syntax=docker/dockerfile:1
FROM debian:trixie-slim AS pack
ARG ARCHIVE
ARG STAMP
RUN --mount=type=cache,id=adventofhell-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=adventofhell-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=adventofhell-cargo-target,target=/app/target \
    set -eu; \
    mkdir -p /out; \
    if [ -d /app/target ] && [ -n "$(ls -A /app/target 2>/dev/null)" ]; then \
      echo "docker-cargo-cache: extracting cache mounts (${STAMP})"; \
      tar --format=posix -C / -cf "/out/${ARCHIVE}" \
        usr/local/cargo/registry \
        usr/local/cargo/git \
        app/target; \
      ls -lh "/out/${ARCHIVE}"; \
    else \
      echo "docker-cargo-cache: /app/target is empty; skipping extract (${STAMP})"; \
    fi

FROM scratch
COPY --from=pack /out/ /
EOF
    ;;

  *)
    echo "usage: $0 {env-key|inject|extract} ..." >&2
    exit 2
    ;;
esac
