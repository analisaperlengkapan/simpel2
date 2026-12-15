# Multi-stage build for Perlengkapan with Nginx - PORT 8080
#
# Toolchain: STABLE, pinned — same channel as every `layanan/*/Dockerfile`.
# This used to be `rustlang/rust:nightly`, a FLOATING tag inherited from the
# leptos template in the initial commit. It was never a requirement: neither FE
# crate contains a single `#![feature(...)]`, and CI type-checks both against
# stable via `cargo check -p perlengkapan-microfrontend --target
# wasm32-unknown-unknown` (`.github/actions/setup-rust` pins 1.97.1).
# What the floating tag DID do was let nightly-2026-07-25 into the build, where
# `cargo chef cook --release` hit a rustc ICE compiling tokio ("not immediate",
# rustc_codegen_ssa/src/mir/operand.rs:291) under the workspace's fat-LTO
# release profile — failing the shared e2e image build and skipping every e2e
# job. The backend images cook the identical tokio with the identical profile on
# stable without incident, so pinning here closes the last hole in the F-CI
# toolchain pin.
FROM rust:1.100-bookworm AS chef
RUN cargo install cargo-chef --locked

FROM chef as planner
WORKDIR /workspace
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef as builder
WORKDIR /workspace

# Install cmake and build dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev protobuf-compiler \
    cmake clang libclang-dev perl \
    libc6-dev libc6-dev-i386 llvm lld \
    curl ca-certificates \
    && rm -rf /var/lib/apt/lists/*
ENV BINDGEN_EXTRA_CLANG_ARGS="-I/usr/include -I/usr/include/x86_64-linux-gnu"

# Cook dependencies
COPY --from=planner /workspace/recipe.json recipe.json
ENV CC_wasm32_unknown_unknown=clang
ENV CFLAGS_wasm32_unknown_unknown="--target=wasm32-unknown-unknown"
ENV AR_wasm32_unknown_unknown=llvm-ar
# Cargo profile. `release` (the default) is what every deployed image uses:
# release.yml builds it from source and never passes this argument. CI's e2e
# images pass `e2e` (root Cargo.toml): the same panic/overflow behaviour as
# release at a fraction of the compile time, never deployed. Not release means
# no wasm-opt either, so the wasm is larger; the e2e suites do not care.
ARG CARGO_PROFILE=release
RUN cargo chef cook --profile ${CARGO_PROFILE} --recipe-path recipe.json

# Install WASM toolchain
RUN rustup target add wasm32-unknown-unknown
# Pin + --locked: an unlocked `cargo install trunk` on the nightly base resolves
# trunk's transitive deps to latest, which currently pulls a broken `time` combo
# (E0119 conflicting impl) and fails the build. --locked uses trunk's own lockfile.
RUN cargo install trunk --version 0.21.14 --locked
RUN cargo install wasm-bindgen-cli --version 0.2.100

# Copy source code
COPY . .

# Build perlengkapan
WORKDIR /workspace/antarmuka/perlengkapan

# Ensure CSS file exists (handled by trunk)
RUN mkdir -p dist

# Set environment variables for wasm-bindgen
ENV WASM_BINDGEN_WEAKREF=1
ENV RUST_BACKTRACE=1

# Fix wasm-bindgen cache issue
RUN mkdir -p /root/.cache/trunk/wasm-bindgen-0.2.100
RUN cp /usr/local/cargo/bin/wasm-bindgen /root/.cache/trunk/wasm-bindgen-0.2.100/wasm-bindgen || true

# Pre-seed EVERY tool trunk downloads, via the same script CI runs.
#
# trunk fetches these from GitHub releases with a single-shot reqwest call — no
# retry, ~30 s budget — from the asset pipeline, i.e. AFTER the ~10-minute wasm
# compile. One dropped connection therefore throws away the whole build, which is
# how CI run 30778635010 died ("failed downloading release archive / error
# sending HTTP request / client error (SendRequest)" for tailwindcss-linux-x64).
# It is the fourth build-time network fetch to bite this repo (#114 floating
# nightly, #711 actionlint via the GitHub API, the Blade plugin tag).
#
# The script reads each version from the same source trunk does (Trunk.toml
# `[tools]`, Cargo.lock for wasm-bindgen) and fails on a pin it cannot fetch, so
# a hand-maintained path here cannot drift from trunk's expectation — which is
# how the previous per-tool copies let tailwindcss and wasm-opt rot separately.
# The `wasm-bindgen-0.2.100` line above is the image's CLI version, not
# trunk's: trunk resolves wasm-bindgen from Cargo.lock and ignores a mismatch.
# Absolute paths: this RUN executes with WORKDIR /workspace/antarmuka/perlengkapan.
RUN /workspace/infra/scripts/preseed-trunk-tools.sh /workspace/antarmuka/perlengkapan /workspace

# Build with trunk (release mode unless CARGO_PROFILE says otherwise).
# Assets served at the /perlengkapan/simpel/ path prefix (the microfrontend's
# mount point). Browser URL `/perlengkapan/simpel/...` matches `<base href>` in
# index.html dan WASM router base path.
RUN if [ "${CARGO_PROFILE}" = "release" ]; then \
        trunk build --release --public-url "/perlengkapan/simpel/"; \
    else \
        trunk build --release=false --cargo-profile "${CARGO_PROFILE}" --public-url "/perlengkapan/simpel/"; \
    fi

# SHA-256 of every inline <script> in the BUILT index.html, for the opt-in
# hash-based CSP (`CSP_HASH_MODE=true` in the entrypoint replaces
# `script-src 'unsafe-inline'`). Computed here because only this stage knows the
# final page — Trunk's boot script carries content-hashed filenames, so its hash
# changes every build. Fails the build if the page has no inline script.
RUN apt-get update && apt-get install -y --no-install-recommends python3 \
    && rm -rf /var/lib/apt/lists/* \
    && python3 /workspace/infra/scripts/csp-script-hashes.py dist/index.html > csp-script-hashes.txt

# Pre-compress the WASM (>99% of the bytes: 15.0 MB / 8.5 MB raw). Measured on the Perlengkapan release
# build: gzip level 1 (nginx's dynamic default) 4.83 MB, gzip -9 4.10 MB, Brotli q11 2.29 MB. nginx here
# has no Brotli module, so it negotiates the `.br` file itself and falls back to `.gz` (gzip_static).
# The originals stay: a client that accepts neither gets them as before.
RUN apt-get update && apt-get install -y --no-install-recommends brotli \
    && rm -rf /var/lib/apt/lists/* \
    && for f in dist/*.wasm; do brotli -q 11 -k "$f" && gzip -9 -k "$f"; done \
    && ls -l dist/*.wasm*

# Stage 2: Nginx for serving build output - LISTEN ON PORT 8080
# nginx-unprivileged runs as non-root (uid 101) on 8080 — clears Trivy DS-0002.
# pid relocated to /tmp in nginx.conf; the html chown below (already present)
# lets the entrypoint write config.json. USER root only for the setup RUNs.
FROM nginxinc/nginx-unprivileged:alpine
USER root

# Copy perlengkapan-specific nginx config
COPY antarmuka/perlengkapan/nginx.conf /etc/nginx/nginx.conf

# Copy build output to Nginx html dir di
# /usr/share/nginx/html/perlengkapan/simpel — match URL prefix.
RUN rm -rf /usr/share/nginx/html/* && \
    mkdir -p /usr/share/nginx/html/perlengkapan
COPY --from=builder /workspace/antarmuka/perlengkapan/dist /usr/share/nginx/html/perlengkapan/simpel
COPY --from=builder /workspace/antarmuka/perlengkapan/csp-script-hashes.txt /usr/share/nginx/csp-script-hashes.txt

# Change ownership so the entrypoint (uid 101) can write config.json and
# substitute the upstream placeholders in nginx.conf in place.
RUN chown -R nginx:nginx /usr/share/nginx/html \
    && chown nginx:nginx /etc/nginx/nginx.conf

# Copy entrypoint script
COPY antarmuka/perlengkapan/entrypoint.sh /docker-entrypoint.sh
RUN chmod +x /docker-entrypoint.sh

# Drop back to the non-root nginx user (uid 101) for runtime.
USER nginx

# Expose port 8080 (match K8s deployment)
EXPOSE 8080

ENTRYPOINT ["/docker-entrypoint.sh"]
# Run nginx in foreground
CMD ["nginx", "-g", "daemon off;"]
