# syntax=docker/dockerfile:1
# Pinned rather than `latest-rust-1-trixie`: every new tag (each cargo-chef or Rust release, and each
# rebuild of the Rust image) changes the base, which throws away the cached apt and dependency layers
# below, so the next image recompiles whisper.cpp and every crate. Bump it on purpose.
FROM lukemathwalker/cargo-chef:0.1.78-rust-1.100.0-trixie AS chef
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang libclang-dev pkg-config libopus-dev \
    libvulkan-dev glslc \
    && rm -rf /var/lib/apt/lists/*
# Build whisper.cpp for any x86-64 CPU with AVX2, not for the build machine's: by default it's tuned
# with -march=native, so an image built on a CI runner with AVX-512/AMX dies with "Illegal
# instruction" while loading the model on the Steam Machine's AMD CPU. whisper-rs-sys passes GGML_*
# variables to whisper.cpp's CMake. scripts/check-portable.sh guards this in CI.
ENV GGML_NATIVE=OFF
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
# Dependencies (incl. whisper.cpp) are cached in this layer until Cargo.toml/lock change.
RUN cargo chef cook --release --features gpu --recipe-path recipe.json
# Only what the crate compiles in, so a change to the README, CI, scripts or deploy files doesn't
# rebuild it.
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY migrations migrations
COPY assets assets
RUN cargo build --release --features gpu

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
COPY --link --from=builder /app/target/release/adventofhell /usr/local/bin/adventofhell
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
