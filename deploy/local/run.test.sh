#!/bin/sh
# `run.sh prune` removes only this repository's own Docker data: every Docker command it runs
# prunes images by the label this repository's Compose files put on each image they build, and none
# prunes the whole machine. Docker is a fake on PATH that only notes its arguments, so the test
# removes nothing and needs no Docker.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/xor-run-test.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
mkdir "$scratch/bin"
cat >"$scratch/bin/docker" <<'FAKE'
#!/bin/sh
printf '%s\n' "$*" >>"$XOR_FAKE_DOCKER_CALLS"
FAKE
chmod +x "$scratch/bin/docker"
: >"$scratch/calls"

XOR_FAKE_DOCKER_CALLS="$scratch/calls" PATH="$scratch/bin:$PATH" sh "$here/run.sh" prune

fail() {
  echo "run.sh prune: $1" >&2
  cat "$scratch/calls" >&2
  exit 1
}
[ -s "$scratch/calls" ] || fail "ran no Docker command"
while IFS= read -r call; do
  case $call in
    "image prune "*"--filter label=xor.local "*) ;;
    *) fail "ran a Docker command without this repository's label: $call" ;;
  esac
done <"$scratch/calls"
if grep -q "system prune" "$scratch/calls"; then
  fail "pruned the whole machine"
fi
# The label it prunes by is on every image the Compose files build: compose.yaml's units' through
# their shared build, which carries it, and the local run's test model provider on its own.
shared=$(sed -n '/^x-build: &build$/,/^[^ ]/p' "$root/compose.yaml")
printf '%s\n' "$shared" | grep -q '^    xor\.local: "true"$' || fail "compose.yaml's shared build has no label"
if grep '^ *build:' "$root/compose.yaml" | grep -v -q '<<: \*build'; then
  fail "compose.yaml builds an image without its shared build"
fi
builds=$(grep -c '^ *build:' "$root/deploy/local/compose.yaml" || true)
labeled=$(grep -c '^ *xor\.local: "true"$' "$root/deploy/local/compose.yaml" || true)
[ "$labeled" -eq "$builds" ] || fail "deploy/local/compose.yaml builds $builds images, $labeled labeled"
for file in deploy/local/console.yaml services/conductor/tests/e2e/compose.yaml; do
  if grep -q '^ *build:' "$root/$file"; then fail "$file builds an image this test does not check"; fi
done
echo "run.sh prune removes only images labeled xor.local"
