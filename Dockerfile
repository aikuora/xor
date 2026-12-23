# The platform's units, built from the one Cargo workspace: `docker build --target <unit> .`.
# Compose builds every unit from here; the build stage is shared, and its caches persist between
# builds so a change recompiles only what it touches. Every unit is built in one cargo build, each
# with `link`'s TLS: the units reach each other, PostgreSQL and OpenBao over TLS, trusting only the
# installation's authority.
# The local run's test model provider, `model`, its test issuer, `issuer`, and the tool that makes
# an installation's keys, `keys`, have stages of their own that no unit's image builds.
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
    cargo build --release --locked -p conductor -p egress -p sandbox -p vault \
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

# The test issuer, which stands in for the team issuer, for the local run and the tests only: built
# in a cargo build of its own, so it shares no features with a unit, and copied into no unit's
# image.
FROM source AS issuer-build
ARG XOR_CARGO_TARGET=xor-cargo-target
RUN --mount=type=cache,id=xor-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${XOR_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p test-issuer \
    && mkdir -p /out \
    && cp target/release/issuer /out/

# Its provider port and its control port.
FROM runtime AS issuer
COPY --from=issuer-build /out/issuer /usr/local/bin/issuer
EXPOSE 8080 8081
ENTRYPOINT ["issuer"]

# The tool that makes an installation's authority, its servers' certificates, conductor's request
# keys and the engine's own key, for the local run only: built in a cargo build of its own, and
# copied into no unit's image. It writes into the folder mounted at `/keys`, as the user who runs
# it.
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

# sandbox's builds compile a bundle with ComponentizeJS on Node: the compiler is a pnpm workspace
# of its own, so its dependencies come from its own lockfile, with no other package's manifest, and
# a change to the repository's other packages never installs them again.
FROM node:26.15.0-trixie-slim AS compiler
WORKDIR /src/services/sandbox/compiler
RUN npm install --global --no-fund --no-audit pnpm@12.29.0
COPY services/sandbox/compiler/package.json services/sandbox/compiler/pnpm-lock.yaml \
    services/sandbox/compiler/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile --prod
COPY services/sandbox/compiler/compile.mjs ./

# The main process runs as root, with only the capabilities Compose leaves it, and starts each
# project's process under a user of its own, to whom it gives the project's folder of kept compiled
# components and a home, where the build's Node keeps the Wasmtime cache of ComponentizeJS's own
# engine. Both folders live as long as the container, since the key that tags kept components is
# drawn anew at each start; only root lists them, and only root reaches `keys`, where sandbox's key
# to conductor is mounted.
FROM node:26.15.0-trixie-slim AS sandbox
RUN install --directory --mode 0711 /var/lib/xor/compiled /var/lib/xor/homes \
    && install --directory --mode 0700 /var/lib/xor/keys
COPY --from=compiler /src /opt/xor
COPY contracts/external/tool.wit /opt/xor/tool.wit
COPY --from=build /out/sandbox /usr/local/bin/sandbox
ENV XOR_SANDBOX_NODE=/usr/local/bin/node \
    XOR_SANDBOX_COMPILER=/opt/xor/services/sandbox/compiler/compile.mjs \
    XOR_SANDBOX_WIT=/opt/xor/tool.wit \
    XOR_SANDBOX_COMPILED=/var/lib/xor/compiled \
    XOR_SANDBOX_HOMES=/var/lib/xor/homes
ENTRYPOINT ["sandbox"]
