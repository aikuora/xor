# The platform's units, built from the one Cargo workspace: `docker build --target <unit> .`.
# Compose builds every unit from here; the build stage is shared, and its caches persist between
# builds so a change recompiles only what it touches. vault is built on its own, since cargo unifies
# the features of the packages one build names: it still reaches OpenBao in plain HTTP, which a
# client built with the system's roots cannot do in an image that holds none.
# The local run's test model provider, `model`, and the tool that makes an installation's keys,
# `keys`, have stages of their own that no unit's image builds.
# Every worktree shares the machine's one BuildKit, so the cargo target cache is named by the build
# argument XOR_CARGO_TARGET, which Compose sets per worktree: a build never reuses artifacts another
# worktree compiled from other sources. The registry cache, which holds only downloaded crates, stays
# shared.

FROM rust:1.100.1-slim-trixie AS source
WORKDIR /src
COPY . .

FROM source AS build
ARG XOR_CARGO_TARGET=xor-cargo-target
RUN --mount=type=cache,id=xor-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${XOR_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p conductor -p egress -p sandbox \
    && cargo build --release --locked -p vault \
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

# The test model provider, for the local run and the tests only: built in a cargo build of its own,
# so it shares no features with a unit, and copied into no unit's image.
FROM source AS model-build
ARG XOR_CARGO_TARGET=xor-cargo-target
RUN --mount=type=cache,id=xor-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${XOR_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p test-model \
    && mkdir -p /out \
    && cp target/release/model /out/

# Its provider port and its control port.
FROM runtime AS model
COPY --from=model-build /out/model /usr/local/bin/model
EXPOSE 8080 8081
ENTRYPOINT ["model"]

# The tool that makes an installation's authority, its servers' certificates and conductor's
# request keys, for the local run only: built in a cargo build of its own, and copied into no
# unit's image. It writes into the folder mounted at `/keys`, as the user who runs it.
FROM source AS keys-build
ARG XOR_CARGO_TARGET=xor-cargo-target
RUN --mount=type=cache,id=xor-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${XOR_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p keys \
    && mkdir -p /out \
    && cp target/release/keys /out/

FROM debian:trixie-slim AS keys
COPY --from=keys-build /out/keys /usr/local/bin/keys
ENTRYPOINT ["keys", "/keys"]

# sandbox's builds compile a bundle with ComponentizeJS on Node: its dependencies come from the
# lockfile, and only the compiler's own reach the image.
FROM node:26.15.0-trixie-slim AS compiler
WORKDIR /src
RUN npm install --global --no-fund --no-audit pnpm@12.29.0
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY services/sandbox/compiler/package.json services/sandbox/compiler/
COPY sdk/typescript/package.json sdk/typescript/
COPY cli/tests/deployed/package.json cli/tests/deployed/
RUN pnpm install --frozen-lockfile --prod --filter compiler
COPY services/sandbox/compiler/compile.mjs services/sandbox/compiler/

# The user has a home only for the Wasmtime cache of ComponentizeJS's own engine, which the code it
# compiles cannot reach, and a folder for the projects' kept compiled components, which lives as
# long as the container, since the key that tags them is drawn anew at each start.
FROM node:26.15.0-trixie-slim AS sandbox
RUN useradd --system --uid 10001 --create-home xor \
    && install --directory --owner xor --mode 0700 /var/lib/xor/compiled
COPY --from=compiler /src /opt/xor
COPY contracts/external/tool.wit /opt/xor/tool.wit
COPY --from=build /out/sandbox /usr/local/bin/sandbox
ENV XOR_SANDBOX_NODE=/usr/local/bin/node \
    XOR_SANDBOX_COMPILER=/opt/xor/services/sandbox/compiler/compile.mjs \
    XOR_SANDBOX_WIT=/opt/xor/tool.wit \
    XOR_SANDBOX_COMPILED=/var/lib/xor/compiled
USER xor
ENTRYPOINT ["sandbox"]
