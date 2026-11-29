# syntax=docker/dockerfile:1
# BuildKit selects the target platform's native musl compiler, libc and C assembler.
FROM docker.io/library/rust:1.100.0-alpine@sha256:8d0e82abfdf9a38071e07cabc5afba4ddbe077631a80e4e742a760c38beadc33 AS build
ARG TARGETARCH
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
# The official Alpine image can lag the repository's Rust patch release.
RUN rustup toolchain install --no-self-update
COPY .cargo/ .cargo/
COPY .sqlx/ .sqlx/
COPY migrations/ migrations/
COPY crates/ crates/
COPY apps/server/ apps/server/
COPY apps/worker/ apps/worker/
COPY apps/migrate/ apps/migrate/
ARG COMPONENT
RUN --mount=type=cache,id=rust-backend-registry-${TARGETARCH},target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=rust-backend-target-${TARGETARCH},target=/src/target,sharing=locked <<'EOF'
set -eu
case "${COMPONENT:-}" in
    api) package=server ;;
    worker|migrate) package="$COMPONENT" ;;
    *) echo "COMPONENT must be api, worker or migrate" >&2; exit 1 ;;
esac
case "$TARGETARCH" in
    amd64) target=x86_64-unknown-linux-musl ;;
    arm64) target=aarch64-unknown-linux-musl ;;
    *) echo "Unsupported architecture: $TARGETARCH" >&2; exit 1 ;;
esac
# Source timestamps can go backwards between checkouts. Reuse compiled third-party
# dependencies, never a workspace artifact from another build.
cargo clean --locked --release --target "$target" --workspace
RUSTFLAGS="-C target-feature=+crt-static" cargo build --locked --release --target "$target" -p "$package" --bin "$package"
cp "target/$target/release/$package" /service
readelf --wide --program-headers --dynamic /service > /tmp/service.elf
if grep -E '^[[:space:]]*INTERP[[:space:]]|\(NEEDED\)' /tmp/service.elf; then
    echo "$package requires a dynamic loader or shared library" >&2
    exit 1
fi
EOF

FROM gcr.io/distroless/static-debian13:nonroot@sha256:8ce6dd87e9823c5b48dcfb2c8604714ccb351ce59607327bcc4957448da279b5
COPY --from=build /service /usr/local/bin/service
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/service"]
