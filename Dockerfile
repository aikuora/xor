# The platform's units, built from the one Cargo workspace: `docker build --target <unit> .`.
# Compose builds every unit from here; the build stage is shared, and its caches persist between
# builds so a change recompiles only what it touches. egress is built on its own, since cargo unifies
# the features of the packages one build names: built together, its TLS would reach every unit.

FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,id=xor-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=xor-cargo-target,target=/src/target,sharing=locked \
    cargo build --release --locked -p conductor -p vault -p sandbox \
    && cargo build --release --locked -p egress \
    && mkdir -p /out \
    && cp target/release/conductor target/release/vault target/release/egress \
      target/release/sandbox /out/

# Every unit runs as an unprivileged user with nothing but its binary, and what it reaches with.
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
CMD ["serve"]

# egress reaches model providers over TLS, verified against the system's certificate authorities, so
# its image alone carries them.
FROM runtime AS egress
USER root
RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
USER xor
COPY --from=build /out/egress /usr/local/bin/egress
ENTRYPOINT ["egress"]

# sandbox's builds compile a bundle with ComponentizeJS on Node: its dependencies come from the
# lockfile, and only the compiler's own reach the image.
FROM node:26.15.0-trixie-slim AS compiler
WORKDIR /src
RUN npm install --global --no-fund --no-audit pnpm@12.29.0
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY services/sandbox/compiler/package.json services/sandbox/compiler/
COPY sdk/typescript/package.json sdk/typescript/
COPY services/conductor/tests/e2e/add-note/package.json services/conductor/tests/e2e/add-note/
RUN pnpm install --frozen-lockfile --prod --filter compiler
COPY services/sandbox/compiler/compile.mjs services/sandbox/compiler/

# The user has a home only for the Wasmtime cache of ComponentizeJS's own engine, which the code it
# compiles cannot reach.
FROM node:26.15.0-trixie-slim AS sandbox
RUN useradd --system --uid 10001 --create-home xor
COPY --from=compiler /src /opt/xor
COPY contracts/external/tool.wit /opt/xor/tool.wit
COPY --from=build /out/sandbox /usr/local/bin/sandbox
ENV XOR_SANDBOX_NODE=/usr/local/bin/node \
    XOR_SANDBOX_COMPILER=/opt/xor/services/sandbox/compiler/compile.mjs \
    XOR_SANDBOX_WIT=/opt/xor/tool.wit
USER xor
ENTRYPOINT ["sandbox"]
