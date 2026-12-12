# The platform's units, built from the one Cargo workspace: `docker build --target <unit> .`.
# Compose builds every unit from here; the build stage is shared, and its caches persist between
# builds so a change recompiles only what it touches.

FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,id=xor-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=xor-cargo-target,target=/src/target,sharing=locked \
    cargo build --release --locked -p conductor -p vault -p egress -p sandbox \
    && mkdir -p /out \
    && cp target/release/conductor target/release/vault target/release/egress \
      target/release/sandbox /out/

# Every unit runs as an unprivileged user with nothing but its binary.
FROM debian:trixie-slim AS runtime
RUN useradd --system --uid 10001 --no-create-home xor
USER xor

FROM runtime AS conductor
COPY --from=build /out/conductor /usr/local/bin/conductor
ENTRYPOINT ["conductor"]
CMD ["serve"]

FROM runtime AS vault
COPY --from=build /out/vault /usr/local/bin/vault
ENTRYPOINT ["vault"]

FROM runtime AS egress
COPY --from=build /out/egress /usr/local/bin/egress
ENTRYPOINT ["egress"]

FROM runtime AS sandbox
COPY --from=build /out/sandbox /usr/local/bin/sandbox
ENTRYPOINT ["sandbox"]
