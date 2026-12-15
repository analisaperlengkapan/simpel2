# Multi-stage build for Portal with Nginx - PORT 8080
#
# Toolchain: STABLE, pinned — see the same note in
# `antarmuka/perlengkapan/Dockerfile`. The floating `rustlang/rust:nightly` tag
# ICE'd on tokio under the fat-LTO release profile; no FE crate needs nightly.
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

# Build portal
WORKDIR /workspace/antarmuka/portal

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
# retry, ~30 s budget — from the asset pipeline, i.e. AFTER the long wasm
# compile, so one dropped connection discards the whole build (CI run
# 30778635010 died this way on tailwindcss; 2026-10-27 on wasm-opt). Doing it
# here, before the compile, with curl --retry, turns each into a few seconds of
# retry instead.
#
# The script reads each version from the same source trunk does (Trunk.toml
# `[tools]`, Cargo.lock for wasm-bindgen) and fails on a pin it cannot fetch, so
# a hand-maintained path here cannot drift from trunk's expectation — which is
# how the previous per-tool copies let tailwindcss and wasm-opt rot separately.
# The `wasm-bindgen-0.2.100` line above is the image's CLI version, not
# trunk's: trunk resolves wasm-bindgen from Cargo.lock and ignores a mismatch.
# Absolute paths: this RUN executes with WORKDIR /workspace/antarmuka/portal.
RUN /workspace/infra/scripts/preseed-trunk-tools.sh /workspace/antarmuka/portal /workspace

# Set build-time environment variables for WASM baking
# Build-time fake values, not used anymore but just to keep Trunk happy if still using env!
ARG PORTAL_URL="PORTAL_URL_PLACEHOLDER"
ARG AUTHENC_URL="AUTHENC_URL_PLACEHOLDER"
ENV PORTAL_URL=$PORTAL_URL
ENV AUTHENC_URL=$AUTHENC_URL

# Build with trunk (release mode unless CARGO_PROFILE says otherwise)
# Assets served at /portal/ path prefix
RUN if [ "${CARGO_PROFILE}" = "release" ]; then \
        trunk build --release --public-url "/portal/"; \
    else \
        trunk build --release=false --cargo-profile "${CARGO_PROFILE}" --public-url "/portal/"; \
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

# Stage 2: Nginx untuk serving hasil build - LISTEN ON PORT 8080
# nginx-unprivileged runs as non-root (uid 101) and listens on 8080 by default —
# matches our port and clears Trivy DS-0002 (no root container). pid relocated to
# /tmp in nginx.conf; html chowned so the entrypoint can write config.json.
FROM nginxinc/nginx-unprivileged:alpine
USER root

# Copy portal-specific nginx config
COPY antarmuka/portal/nginx.conf /etc/nginx/nginx.conf

# Copy build output ke Nginx html dir
COPY --from=builder /workspace/antarmuka/portal/dist /usr/share/nginx/html
COPY --from=builder /workspace/antarmuka/portal/csp-script-hashes.txt /usr/share/nginx/csp-script-hashes.txt

# trunk builds with --public-url /portal/ (see above), so index.html requests
# every hashed asset as /portal/<file> — but the dist is copied flat into the
# web root. Without this link nginx 404s the .js/.wasm and the Leptos app
# never mounts (e2e run 28566784769). The self-symlink makes /portal/<file>
# resolve to the same flat files, matching the /portal prefix used behind the
# cluster ingress as well.
RUN ln -sn . /usr/share/nginx/html/portal

# Copy entrypoint script
COPY antarmuka/portal/entrypoint.sh /docker-entrypoint.sh

# Make the web root writable (entrypoint writes config.json), hand nginx.conf
# to the entrypoint so it can substitute the upstream placeholders in place
# (it runs as uid 101), and make the entrypoint executable — then drop back to
# the non-root nginx user.
RUN chown -R nginx:nginx /usr/share/nginx/html \
    && chown nginx:nginx /etc/nginx/nginx.conf \
    && chmod +x /docker-entrypoint.sh
USER nginx

# Expose port 8080 (match K8s deployment)
EXPOSE 8080

ENTRYPOINT ["/docker-entrypoint.sh"]
# Run nginx in foreground
CMD ["nginx", "-g", "daemon off;"]
