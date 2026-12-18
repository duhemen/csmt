# Stage 1: Builder (Rust Edition 2024 + Toolchain C/CMake untuk aws-lc-rs)
FROM rust:slim-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends \
    cmake clang pkg-config libssl-dev ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /usr/src/csmt
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs \
    && cargo build --release \
    && rm -rf src

COPY src ./src
RUN touch src/main.rs && cargo build --release

# Stage 2: Runtime Minimal (Debian Bookworm Slim)
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /usr/src/csmt/target/release/csmt-core /app/csmt-core
COPY static /app/static

RUN mkdir -p /app/certs /app/storage_data
EXPOSE 8443
CMD ["/app/csmt-core"]