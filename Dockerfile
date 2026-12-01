# syntax=docker/dockerfile:1
# Pinned rather than `1-trixie`: a Rust release or image rebuild invalidates the cached apt layer
# and the persisted Cargo cache (keyed on the builder setup up to WORKDIR /app), so the next image
# recompiles whisper.cpp and every crate. Bump it on purpose.
FROM rust:1.100.0-trixie AS builder
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang libclang-dev pkg-config libopus-dev \
    libvulkan-dev glslc \
    && rm -rf /var/lib/apt/lists/*
# Build whisper.cpp for any x86-64 CPU with AVX2, not for the build machine's: by default it's tuned
# with -march=native, so an image built on a CI runner with AVX-512/AMX dies with "Illegal
# instruction" while loading the model on the Steam Machine's AMD CPU. whisper-rs-sys passes GGML_*
# variables to whisper.cpp's CMake. scripts/check-portable.sh guards this in CI.
ENV GGML_NATIVE=OFF
WORKDIR /app
# Only what the crate compiles in, so a change to the README, CI, scripts or deploy files doesn't
# rebuild it.
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY migrations migrations
COPY assets assets
# Named BuildKit cache mounts persist Cargo's registry, git and target directories across builds
# (and across GitHub Actions runs via scripts/docker-cargo-cache.sh + actions/cache), so a
# Cargo.toml/Cargo.lock change only recompiles affected crates instead of rebuilding whisper.cpp and
# every dependency from scratch. Copy the binary out of the mount into the layer, and drop the
# final binary from the mount so it doesn't bloat the persisted cache.
RUN --mount=type=cache,id=adventofhell-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=adventofhell-cargo-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=adventofhell-cargo-target,target=/app/target \
    cargo build --release --features gpu \
    && cp /app/target/release/adventofhell /usr/local/bin/adventofhell \
    && rm -f /app/target/release/adventofhell /app/target/release/adventofhell.d

# Trixie rather than bookworm for a Mesa (25.x) whose RADV drives the Steam Machine's RDNA3 GPU well.
FROM debian:trixie-slim
# Links the GHCR package to the repo (so it shows there and can inherit its visibility).
LABEL org.opencontainers.image.source=https://github.com/SAUCE-2/adventofhell
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libopus0 libgomp1 \
    libvulkan1 mesa-vulkan-drivers \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home hell \
    && mkdir -p /data && chown hell /data
# Pinned to a whisper.cpp HF commit and verified by sha256 (the file's LFS oid). `ADD --checksum`
# needs Dockerfile syntax >= 1.6, hence the `# syntax` line above. --link keeps this and the binary in
# layers of their own that don't depend on the ones above, so a new debian:trixie-slim or apt layer
# neither redownloads the model nor makes the Steam Machine pull its 0.5 GB again.
ADD --link --chmod=a+rX --checksum=sha256:394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2 \
    https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin \
    /models/ggml-large-v3-turbo-q5_0.bin
COPY --link --from=builder /usr/local/bin/adventofhell /usr/local/bin/adventofhell
USER hell
ENV DATABASE_URL=sqlite:///data/adventofhell.db \
    WHISPER_MODEL=/models/ggml-large-v3-turbo-q5_0.bin \
    KARAOKE_TRACK=/data/last-christmas.mp3
VOLUME /data
CMD ["adventofhell"]
# Shown by /status; .git is dockerignored, so CI passes the commit and its version in. Set last, and
# read at runtime rather than compiled in, so a new commit only changes this metadata and doesn't
# rebuild the binary.
ARG GIT_SHA VERSION
ENV GIT_SHA=$GIT_SHA VERSION=$VERSION
