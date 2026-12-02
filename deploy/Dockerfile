# Build and run the relay. TLS is handled by Caddy (see Caddyfile).
FROM rust:1.85-slim AS build
WORKDIR /src
COPY Cargo.toml ./
COPY crates ./crates
RUN cargo build --release -p relay

FROM debian:bookworm-slim
RUN useradd --system --no-create-home relay
COPY --from=build /src/target/release/relay /usr/local/bin/relay
USER relay
ENV RELAY_BIND=0.0.0.0:8080
EXPOSE 8080
CMD ["relay"]
