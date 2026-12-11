#!/bin/sh
# Runs cargo with the given arguments. On a developer's machine it compiles through sccache, whose
# cache holds at most 4 GB so the Mac's disk does not fill; the CI caches with rust-cache instead.
# sccache runs by its path: proto's shim would look for `.prototools` in each crate's folder.
set -eu
if [ -z "${CI:-}" ]; then
  RUSTC_WRAPPER="$(proto bin sccache --reporter text)"
  SCCACHE_CACHE_SIZE=4G
  export RUSTC_WRAPPER SCCACHE_CACHE_SIZE
fi
exec cargo "$@"
