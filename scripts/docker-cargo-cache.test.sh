#!/usr/bin/env bash
# Tests docker-cargo-cache.sh env-key hashing and missing-archive handling. Used by CI; run it
# locally with scripts/docker-cargo-cache.test.sh.
set -euo pipefail

DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SCRIPT=$DIR/docker-cargo-cache.sh
REPO_DOCKERFILE=$DIR/../Dockerfile
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

# Real Dockerfile produces a 12-char hex key.
real_key=$("$SCRIPT" env-key "$REPO_DOCKERFILE")
[[ "$real_key" =~ ^[0-9a-f]{12}$ ]] || fail "unexpected env-key: $real_key"

# Runtime-stage edits and comments keep the same key.
base=$T/base.Dockerfile
cat >"$base" <<'EOF'
# syntax=docker/dockerfile:1
FROM rust:1.100.0-trixie AS builder
RUN apt-get update && apt-get install -y cmake
ENV GGML_NATIVE=OFF
WORKDIR /app
COPY src src
FROM debian:trixie-slim
ENV FOO=1
EOF

same=$T/same.Dockerfile
cat >"$same" <<'EOF'
# syntax=docker/dockerfile:1
# Extra comment in builder
FROM rust:1.100.0-trixie AS builder

RUN apt-get update && apt-get install -y cmake
ENV GGML_NATIVE=OFF
WORKDIR /app
COPY src src
COPY assets assets
FROM debian:trixie-slim
ENV FOO=2 BAR=3
EOF

k_base=$("$SCRIPT" env-key "$base")
k_same=$("$SCRIPT" env-key "$same")
[ "$k_base" = "$k_same" ] || fail "comments/runtime edits changed key: $k_base vs $k_same"

# Bumping the Rust tag changes the key.
bumped=$T/bumped.Dockerfile
sed 's/rust:1.100.0-trixie/rust:1.101.0-trixie/' "$base" >"$bumped"
k_bumped=$("$SCRIPT" env-key "$bumped")
[ "$k_base" != "$k_bumped" ] || fail "rust tag bump kept same key: $k_base"

# Changing native build flags changes the key.
native=$T/native.Dockerfile
sed 's/GGML_NATIVE=OFF/GGML_NATIVE=ON/' "$base" >"$native"
k_native=$("$SCRIPT" env-key "$native")
[ "$k_base" != "$k_native" ] || fail "GGML_NATIVE change kept same key: $k_base"

# Missing WORKDIR /app marker fails loudly.
broken=$T/broken.Dockerfile
printf 'FROM rust:1.100.0-trixie\n' >"$broken"
if "$SCRIPT" env-key "$broken" >/dev/null 2>&1; then
  fail "missing WORKDIR /app should have failed"
fi

# Missing archive on inject is a clean no-op (cold cache).
"$SCRIPT" inject unused-builder "$T/does-not-exist.tar" >/dev/null

echo "docker-cargo-cache: ok"
