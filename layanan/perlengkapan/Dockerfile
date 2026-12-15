# Stage 1: Chef
FROM rust:1.100-slim-bookworm AS chef
RUN cargo install cargo-chef --locked
WORKDIR /workspace

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# Stage 2: Builder
FROM chef AS builder
COPY --from=planner /workspace/recipe.json recipe.json
# Install dependencies
RUN apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 update && apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 install -y \
    pkg-config \
    libssl-dev \
    protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*
# Cook dependencies
# Cargo profile. `release` (the default) is what every deployed image uses:
# release.yml builds it from source and never passes this argument. CI's e2e
# images pass `e2e` (root Cargo.toml): the same panic/overflow behaviour as
# release at a fraction of the compile time, never deployed.
ARG CARGO_PROFILE=release
RUN cargo chef cook --profile ${CARGO_PROFILE} --recipe-path recipe.json

COPY . .
# Patch Cargo.toml to trim workspace members to just what's needed for this image
RUN sed -i '/members\s*=\s*\[/,/\]/d' Cargo.toml && \
    sed -i '/\[workspace\]/a members = ["lib/core", "lib/backend", "lib/crypto", "lib/perlengkapan", "layanan/integrasi", "layanan/perlengkapan"]' Cargo.toml || true

# Build (profile above)
RUN cargo build --profile ${CARGO_PROFILE} -p layanan-perlengkapan

# Runtime stage
FROM debian:bookworm-slim
ARG CARGO_PROFILE=release

WORKDIR /app

# Install runtime dependencies
RUN apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 update && apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20 install -y \
    ca-certificates \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN useradd -m -u 1000 appuser

# Copy binary
COPY --from=builder /workspace/target/${CARGO_PROFILE}/layanan-perlengkapan /app/perlengkapan

# Set ownership
RUN chown -R appuser:appuser /app

USER appuser

# Set environment
ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=3020

# Health check
HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD ["curl", "-f", "http://localhost:3020/health"]

EXPOSE 3020

CMD ["/app/perlengkapan"]
