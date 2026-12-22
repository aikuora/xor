#!/bin/sh
# Runs cargo with the given arguments. On a developer's machine it compiles through sccache, whose
# cache holds at most 4 GB so the Mac's disk does not fill; the CI caches with rust-cache instead.
# sccache runs by its path: proto's shim would look for `.prototools` in each crate's folder.
#
# The PostgreSQL and OpenBao containers a test starts are labeled with this script's process id
# (`XOR_TEST_OWNER`), and removed when it ends, and at every start once their own run has ended: a
# test process killed before its container drops (a timeout, or a run stopped beside a task that
# failed) would otherwise leave it running, slowing every run after it.
set -eu
if [ -z "${CI:-}" ]; then
  RUSTC_WRAPPER="$(proto bin sccache --reporter text)"
  SCCACHE_CACHE_SIZE=4G
  export RUSTC_WRAPPER SCCACHE_CACHE_SIZE
fi
if [ -n "${XOR_TEST_OWNER:-}" ] || ! command -v docker >/dev/null 2>&1; then
  exec cargo "$@"
fi
# The tests' containers and their removal use the daemon of the current Docker context, as
# `repo:integration` does; without it the tests would reach `/var/run/docker.sock`, which on a Mac
# with two engines is another daemon than the one `docker` reaches.
DOCKER_HOST="${DOCKER_HOST:-$(docker context inspect --format '{{.Endpoints.docker.Host}}' 2>/dev/null || true)}"
[ -n "$DOCKER_HOST" ] || unset DOCKER_HOST
XOR_TEST_OWNER=$$
export DOCKER_HOST XOR_TEST_OWNER
# Removes the labeled containers whose run has ended, and this run's own once it ends.
removed() {
  docker ps -a --filter label=xor.test-owner --format '{{.ID}} {{.Label "xor.test-owner"}}' \
    2>/dev/null | while read -r id owner; do
    [ -n "$owner" ] || continue
    if [ "$owner" = "$XOR_TEST_OWNER" ] && [ "$1" = ended ] || ! kill -0 "$owner" 2>/dev/null; then
      docker rm -f "$id" >/dev/null 2>&1 || true
    fi
  done
}
removed started
trap 'removed ended' EXIT
# cargo runs as a child, so a signal that stops this script reaches it, and the script still
# removes the containers once cargo has stopped.
cargo "$@" &
child=$!
trap 'kill -TERM "$child" 2>/dev/null || true' INT TERM
status=0
wait "$child" || status=$?
while kill -0 "$child" 2>/dev/null; do
  wait "$child" || status=$?
done
exit "$status"
