FROM rust:1.100-slim AS builder
WORKDIR /build
COPY . .
ARG ATLIFY_RELAY_TOKEN=""
ENV RUSTFLAGS="--remap-path-prefix=/root=/build"
RUN ATLIFY_RELAY_TOKEN="$ATLIFY_RELAY_TOKEN" cargo build --release --locked

FROM debian:bookworm-slim
RUN useradd -r -u 10001 heim && mkdir -p /var/lib/heim && chown heim:heim /var/lib/heim
COPY --from=builder /build/target/release/heim /usr/local/bin/heim
USER heim
VOLUME ["/var/lib/heim"]
ENTRYPOINT ["/usr/local/bin/heim", "start", "--data-dir", "/var/lib/heim"]
