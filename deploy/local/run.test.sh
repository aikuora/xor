#!/bin/sh
# `run.sh prune` removes only this repository's own Docker data: every Docker command it runs
# prunes images by the label this repository's Compose files put on each image they build, and none
# prunes the whole machine. And `run.sh up` prints its labels, the team issuer's three after the
# others, and `run.sh ports` the team issuer's two ports after the others. Docker is a fake on PATH
# that only notes its arguments and answers each published port asked for, so the test removes
# nothing and needs no Docker; `up` writes only the files of a Compose project of its own, removed
# after.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/xor-run-test.XXXXXX")
project=xor-run-test-$$
# `up` prunes once a week and marks when it did: the mark is put back as it was.
mark="$root/target/local/last-prune"
if [ -f "$mark" ]; then cp -p "$mark" "$scratch/mark"; fi
restore() {
  if [ -f "$scratch/mark" ]; then cp -p "$scratch/mark" "$mark"; else rm -f "$mark"; fi
  rm -rf "$scratch" "$root/target/local/$project"
}
trap restore EXIT
mkdir "$scratch/bin"
cat >"$scratch/bin/docker" <<'FAKE'
#!/bin/sh
printf '%s\n' "$*" >>"$XOR_FAKE_DOCKER_CALLS"
case "$*" in
  *" port issuer 8081") echo 127.0.0.1:41081 ;;
  *" port "*) echo 127.0.0.1:40000 ;;
esac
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

# `up` and `ports`, the fake answering each port it is asked for.
: >"$scratch/calls"
local_run() {
  XOR_LOCAL_PROJECT=$project XOR_FAKE_DOCKER_CALLS="$scratch/calls" PATH="$scratch/bin:$PATH" \
    sh "$here/run.sh" "$1"
}
printed=$(local_run up)
labels=$(printf '%s\n' "$printed" | sed -n 's/^\([^:]*\): .*/\1/p')
expected='platform
issuer
client id
client secret
test app client id
test app client secret at Dex
project admin, who redeems the invitation
project admin password
never a project admin
never a project admin password
notes API key, to enter in console
model provider key, to enter in console
notes app, once run.sh app-secret gave it its secret
notes app client id at Dex, to add in console
team-issuer
team-issuer control
team client id'
[ "$labels" = "$expected" ] || { echo "run.sh up printed the labels:" >&2; echo "$labels" >&2; exit 1; }
kept=$(cat "$root/target/local/$project/team-issuer-port")
value() { printf '%s\n' "$printed" | sed -n "s/^$1: //p"; }
[ "$(value team-issuer)" = "http://localhost:$kept" ] || fail "the team issuer is not on its kept port $kept"
[ "$(value 'team-issuer control')" = "http://127.0.0.1:41081" ] || fail "the team issuer's control port"
[ "$(value 'team client id')" = "xor" ] || fail "the team client id"
ports=$(local_run ports | cut -d= -f1 | tr '\n' ' ')
[ "$ports" = "platform dex app notes postgres model team-issuer team-issuer-control " ] ||
  fail "run.sh ports printed $ports"
[ "$(local_run ports | sed -n 's/^team-issuer-control=//p')" = 41081 ] || fail "the control port"
echo "run.sh up and ports print the team issuer's labels and ports after the others"
