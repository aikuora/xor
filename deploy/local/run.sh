#!/bin/sh
# The governed chain on this machine, in Docker: the platform's compose.yaml with the end-to-end
# tests' overlay, which adds the notes API, and the local run's, which adds Dex as the test OIDC
# provider, the test issuer as the team issuer and the test model provider, under a Compose project
# named after this worktree.
#
#   run.sh up       builds and starts everything, the notes web app with its pages built only for
#                   the `app` profile, and prints the platform's address, how to sign in at Dex
#                   (its issuer, the platform's client id and secret, its two test users with their
#                   passwords, and the notes API key a project admin enters through a governance
#                   client), a model provider's key to enter so too, the notes web app's address
#                   and its client id at Dex, which a project admin adds so too, the team issuer's
#                   address, its control port's and the engine's client id there, and, the first
#                   time, the operator's credential; the labels that name `console` mean any
#                   governance client
#   run.sh app-secret <project id>
#                   reads, from its input, the secret the project admin was shown when they added
#                   the notes web app to that project, writes it to the file the app reads, builds
#                   the app's pages, and starts the app for that project, or gives it the new
#                   secret at once
#   run.sh ports    prints `platform=<port>`, `dex=<port>`, `app=<port>`, `notes=<port>`,
#                   `postgres=<port>`, `model=<port>`, the test model provider's control port,
#                   `team-issuer=<port>` and `team-issuer-control=<port>`, the test issuer's
#   run.sh down     stops and removes everything, volumes included
#   run.sh prune    removes this repository's images that no container uses, built over a week
#                   ago, which `up` also does once a week
#
# The project is `xor-<cksum of the worktree's path>`, or XOR_LOCAL_PROJECT when set. Each project
# keeps its own files in target/local/<project>/, removed with it: the service keys, the key
# conductor signs platform tokens with, the installation's authority with each server's certificate
# and key, conductor's request keys and the engine's own key in `keys/`, the notes API key a project admin enters
# through a governance client, Dex's configuration with the client secrets and the test users' passwords, the notes
# app's project and secret, and the four host ports a browser needs fixed, since Dex's
# configuration and the team issuer's setting name them: the platform listener's, Dex's, the notes
# app's and the test issuer's.
# Those four are free loopback ports the operating system gives once per project, checked at every
# start; Docker picks every other host port, so two worktrees never share a project or a port. The
# images' cargo target cache is named after the worktree, whatever the project, so a worktree's
# end-to-end stacks reuse what it compiled, and another worktree's never do.
#
# Dex has two test users: admin@xor.example, who redeems a project's invitation and so becomes its
# project admin, and visitor@xor.example, who is never a project admin, so signing in as them is
# refused. A project trusts this Dex with
#   xor projects create <name> --oidc <issuer> --client-id xor-console
# and the client secret at its prompt; the invitation it prints is the token a governance client
# signs the project admin in with. conductor registers a governance client only when the run starts
# with one, as in
#   XOR_CONDUCTOR_GOVERNANCE_CLIENTS='[{"id":"cli","redirect_uris":["http://127.0.0.1/callback"]}]' moon run local:up
# whose loopback address matches any port. The engine serves no page. A project's runs load the component
# its deploy's build kept. XOR_MODEL_CALL_TIME, when set, is how long egress reads a model's
# answer, as the engine's end-to-end test shortens it. Every model call reaches the test model provider, which accepts any key;
# with XOR_EGRESS_MODEL_PROVIDERS set to nothing, each kind's official address instead, with the
# real key a project admin entered.
#
# Dex's password grant is on here only, so a test gets an end user's ID token without a browser:
# the test app, `test-app`, which a test's project adds, asks for one for either test user with its
# client secret at Dex. Dex also knows the notes app's client, `notes-web`, a confidential client
# with a secret of its own, whose redirect address is the app's callback on its kept port.
#
# The test issuer signs in, with no password, whomever its control port names, with the projects
# their role claim names: a project made with `team: true` is governed by them, and its admins sign
# in there with the engine's client id, `xor`, and no secret.
set -eu
cd "$(dirname "$0")/../.."
root=$(pwd)
worktree=xor-$(printf '%s' "$root" | cksum | cut -d' ' -f1)
project=${XOR_LOCAL_PROJECT:-$worktree}
state=target/local
e2e=services/conductor/tests/e2e

secrets=$state/$project
dex=$secrets/dex
client_id=xor-console
test_app=test-app
notes_web=notes-web
team_client=xor
admin=admin@xor.example
visitor=visitor@xor.example

# The profiles Compose runs with: the notes app's once it has a project, from then on.
profiles() {
  printf '%s' "${COMPOSE_PROFILES-$([ -s "$secrets/app-project" ] && echo app)}"
}

compose() {
  XOR_SECRETS_DIR="$root/$secrets" \
    XOR_NOTES_ENTERED_KEY=$(cat "$secrets/notes-entered-key" 2>/dev/null || true) \
    XOR_PLATFORM_PORT=$(cat "$secrets/platform-port" 2>/dev/null || true) \
    XOR_DEX_PORT=$(cat "$secrets/dex-port" 2>/dev/null || true) \
    XOR_APP_PORT=$(cat "$secrets/app-port" 2>/dev/null || true) \
    XOR_ISSUER_PORT=$(cat "$secrets/team-issuer-port" 2>/dev/null || true) \
    XOR_APP_PROJECT=$(cat "$secrets/app-project" 2>/dev/null || true) \
    COMPOSE_PROFILES=$(profiles) \
    XOR_CARGO_TARGET="xor-cargo-target-$worktree" \
    docker compose -p "$project" -f compose.yaml -f "$e2e/compose.yaml" -f deploy/local/compose.yaml "$@"
}

# A random secret in `file`, made once, readable only by this machine's user.
secret() {
  if [ ! -s "$1" ]; then
    (umask 077 && od -An -N"$2" -tx1 /dev/urandom | tr -d ' \n' >"$1")
  fi
}

# The service keys, one per pair of a calling and a called unit, made once per Compose project:
# conductor's and egress's to vault (`conductor-key`, `egress-key`), egress's to conductor's
# record (`record-key`), conductor's to egress's outbound requests (`outbound-key`), and sandbox's
# to conductor's work API (`sandbox-key`), the root of every project's own key. The containers'
# users read them through Compose's secrets, which are bind mounts, so they are readable by all on
# this machine, in a folder only this project uses.
service_keys() {
  mkdir -p "$secrets"
  for pair in conductor egress record outbound sandbox; do
    secret "$secrets/$pair-key" 32
    chmod 0644 "$secrets/$pair-key"
  done
}

# The key conductor signs platform tokens with, made once per Compose project, read as the service
# keys are: 32 random bytes are a whole Ed25519 private key (RFC 8032), written in PKCS#8's fixed
# form (RFC 8410), its 16-byte prefix in octal, then in base64 on one line.
token_keys() {
  mkdir -p "$secrets"
  if [ ! -s "$secrets/token-keys" ]; then
    (umask 077 && {
      printf '\060\056\002\001\000\060\005\006\003\053\145\160\004\042\004\040'
      dd if=/dev/urandom bs=32 count=1 2>/dev/null
    } | base64 >"$secrets/token-keys")
  fi
  chmod 0644 "$secrets/token-keys"
}

# The installation's authority, each server's certificate and key, conductor's request keys and
# the engine's own key, made once per Compose project by `tools/keys`, in an image the Dockerfile
# builds as it builds the test model provider, run as this machine's user so the files are this
# user's. The authority's private key is never written, so once they are made it signs nothing
# else; removing the folder makes a new set at the next start, and a set made before the engine
# had its own key gets that key alone. The containers' users read them through Compose's secrets,
# as they read the service keys.
keys() {
  mkdir -p "$secrets/keys"
  if [ ! -s "$secrets/keys/ca.pem" ] || [ ! -s "$secrets/keys/engine-key" ]; then
    XOR_KEYS_USER="$(id -u):$(id -g)" COMPOSE_PROFILES=keys compose run --rm --build --no-deps keys
  fi
}

# The notes API's key, made once per Compose project: only the notes API receives it, never vault's
# configuration, so a call carries it only once a project admin entered it through a governance
# client.
entered_key() {
  mkdir -p "$secrets"
  secret "$secrets/notes-entered-key" 24
}

# A key for a model provider, made once per Compose project, for a project admin to enter through
# a governance client: the test model provider accepts any, so it stands for one only this run
# uses.
model_key() {
  mkdir -p "$secrets"
  secret "$secrets/model-key" 24
}

# A loopback port the operating system gives as free now.
free_port() {
  node -e "const s = require('node:net').createServer();
    s.listen(0, '127.0.0.1', () => { process.stdout.write(String(s.address().port)); s.close(); });"
}

# Whether nothing answers at 127.0.0.1:<port> and this machine's user may listen there.
is_free() {
  node -e "const net = require('node:net'); const port = Number(process.argv[1]);
    const probe = net.connect(port, '127.0.0.1');
    probe.on('connect', () => { probe.destroy(); process.exit(1); });
    probe.on('error', () => {
      const server = net.createServer().on('error', () => process.exit(1));
      server.listen(port, '127.0.0.1', () => server.close(() => process.exit(0)));
    });" "$1"
}

# The host port kept for `name`, the one a browser reaches `service`'s `target` port at: given by
# the operating system the first time; then, at every start, it must be free or already held by
# this Compose project, or the start fails naming it and never picks another.
keep_port() {
  name=$1 service=$2 target=$3
  file=$secrets/$name-port
  if [ ! -s "$file" ]; then
    picked=$(free_port)
    while grep -qx "$picked" "$secrets"/*-port 2>/dev/null; do
      picked=$(free_port)
    done
    printf '%s\n' "$picked" >"$file"
    return
  fi
  kept=$(cat "$file")
  held=$(compose port "$service" "$target" 2>/dev/null || true)
  if [ "${held##*:}" != "$kept" ] && ! is_free "$kept"; then
    echo "port $kept, kept in $secrets for $name, is in use: free it, or run \`moon run local:down\`, which removes this project and its kept ports, so the next start picks new ones" >&2
    exit 1
  fi
}

# Dex's configuration, written once per Compose project beside its kept ports: the issuer on Dex's
# port, the platform's client with a secret of its own and its callback on the platform's port,
# the test apps' and the notes app's clients with a secret each, the notes app's callback on its
# port, the password grant for the test apps, and the two test users with a password each. Dex knows
# a password only by its bcrypt hash, which Dex's own image makes with the gomplate it carries, so
# this machine needs no hashing tool. A configuration written before the notes app had a port is
# written again with the same secrets and passwords.
dex_config() {
  if [ -s "$dex/config.yaml" ] && grep -qF -- "- $(app)/callback" "$dex/config.yaml"; then
    return
  fi
  # Dex reads its configuration only as it starts: one running with the older one stops, and `up`
  # starts it again.
  if [ -s "$dex/config.yaml" ]; then
    compose stop dex >/dev/null 2>&1 || true
  fi
  mkdir -p "$dex"
  secret "$secrets/dex-client-secret" 32
  secret "$secrets/test-app-secret" 32
  secret "$secrets/notes-web-secret" 32
  secret "$secrets/admin-password" 12
  secret "$secrets/visitor-password" 12
  hashes=$(
    XOR_ADMIN_PASSWORD=$(cat "$secrets/admin-password")
    XOR_VISITOR_PASSWORD=$(cat "$secrets/visitor-password")
    export XOR_ADMIN_PASSWORD XOR_VISITOR_PASSWORD
    compose run --rm --no-deps -T -e XOR_ADMIN_PASSWORD -e XOR_VISITOR_PASSWORD \
      --entrypoint gomplate dex \
      -i '{{ crypto.Bcrypt (getenv "XOR_ADMIN_PASSWORD") }} {{ crypto.Bcrypt (getenv "XOR_VISITOR_PASSWORD") }}'
  )
  # Dex runs as its own user and reads the file through a bind mount, as vault reads the keys.
  cat >"$dex/config.yaml" <<CONFIG
# Dex, the local run's test OIDC provider, for the Compose project $project; written by
# deploy/local/run.sh. Its signing keys and sign-ins live in memory, so a restart forgets them.
issuer: $(issuer)
storage:
  type: memory
web:
  http: 0.0.0.0:5556
oauth2:
  responseTypes: [code]
  skipApprovalScreen: true
  # The password grant, with the test users' passwords, so a test signs an end user in with no
  # browser; never on outside the local run.
  passwordConnector: local
enablePasswordDB: true
staticClients:
  - id: $client_id
    name: Xor
    secret: $(cat "$secrets/dex-client-secret")
    redirectURIs:
      - $(platform)/v1/sign-in/callback
  - id: $test_app
    name: Test app
    secret: $(cat "$secrets/test-app-secret")
  - id: $notes_web
    name: Notes
    secret: $(cat "$secrets/notes-web-secret")
    redirectURIs:
      - $(app)/callback
staticPasswords:
  - email: $admin
    username: admin
    userID: 6f1d4c3e-2a8b-4f6e-9c1d-3b5a7e9f0a21
    hash: "${hashes% *}"
  - email: $visitor
    username: visitor
    userID: 9a2e5b7c-4d1f-4e3a-8b6c-1f0d2e4a6c83
    hash: "${hashes#* }"
CONFIG
  chmod 0644 "$dex/config.yaml"
  # The app reads its secret at Dex through Compose's secrets, a bind mount, as the units read
  # theirs.
  chmod 0644 "$secrets/notes-web-secret"
}

# The platform's address as a browser reaches it, Dex's issuer, the notes app's address and the
# test issuer's issuer.
platform() {
  printf 'http://localhost:%s' "$(cat "$secrets/platform-port")"
}
issuer() {
  printf 'http://localhost:%s/dex' "$(cat "$secrets/dex-port")"
}
app() {
  printf 'http://localhost:%s' "$(cat "$secrets/app-port")"
}
team_issuer() {
  printf 'http://localhost:%s' "$(cat "$secrets/team-issuer-port")"
}

# How to sign in, as `label: value` lines.
sign_in() {
  printf 'platform: %s\n' "$(platform)"
  printf 'issuer: %s\n' "$(issuer)"
  printf 'client id: %s\n' "$client_id"
  printf 'client secret: %s\n' "$(cat "$secrets/dex-client-secret")"
  printf 'test app client id: %s\n' "$test_app"
  printf 'test app client secret at Dex: %s\n' "$(cat "$secrets/test-app-secret")"
  printf 'project admin, who redeems the invitation: %s\n' "$admin"
  printf 'project admin password: %s\n' "$(cat "$secrets/admin-password")"
  printf 'never a project admin: %s\n' "$visitor"
  printf 'never a project admin password: %s\n' "$(cat "$secrets/visitor-password")"
  printf 'notes API key, to enter in console: %s\n' "$(cat "$secrets/notes-entered-key")"
  printf 'model provider key, to enter in console: %s\n' "$(cat "$secrets/model-key")"
  printf 'notes app, once run.sh app-secret gave it its secret: %s\n' "$(app)"
  printf 'notes app client id at Dex, to add in console: %s\n' "$notes_web"
  printf 'team-issuer: %s\n' "$(team_issuer)"
  printf 'team-issuer control: http://127.0.0.1:%s\n' "$(port issuer 8081)"
  printf 'team client id: %s\n' "$team_client"
}

# The notes web app's pages and the SDK its server runs with, built for the `app` profile alone,
# which serves them; what the builds print goes to the error stream, since `up` prints labels.
build_notes_web() {
  pnpm --filter @aikuora/xor --silent run build >&2
  pnpm --filter notes-web --silent exec vp build >&2
}

# The secret the project admin was shown when they added the notes app to `id`'s project, read
# from the input so it never sits in a command line, written to the file the app reads; then the
# app's pages are built and the app is started for that project, or, already running for it, reads
# the new secret at its next exchange.
app_secret() {
  id=$1
  if ! printf '%s' "$id" | grep -Eqx '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}'; then
    echo "\`$id\` is not a project id" >&2
    exit 2
  fi
  if [ ! -s "$secrets/app-port" ]; then
    echo "this worktree's stack has no notes app port: run \`moon run local:up\` first" >&2
    exit 1
  fi
  IFS= read -r given || true
  if [ -z "$given" ]; then
    echo "no secret on the input: give it the one shown when the app was added" >&2
    exit 2
  fi
  printf '%s\n' "$given" >"$secrets/app-secret"
  printf '%s\n' "$id" >"$secrets/app-project"
  build_notes_web
  # Only the app: the stack already runs what it needs, and bringing its dependencies up again
  # would run the one-shot services again, `openbao-init` revoking the token vault holds.
  compose up --detach --wait --wait-timeout 120 --no-deps app
}

# Removes the images this repository's Compose files built, by the label each carries, that no
# container uses and that were built over a week ago, so repeated builds do not fill the disk. It
# touches nothing else on the machine: no other project's containers, images, networks or volumes,
# and no build cache, which Docker collects on its own.
prune() {
  docker image prune --all --force --filter label=xor.local --filter until=168h >/dev/null
}

# Runs `prune` once a week, noted in target/.
weekly_prune() {
  mark="$state/last-prune"
  if [ ! -f "$mark" ] || [ -n "$(find "$mark" -mtime +7)" ]; then
    prune
    mkdir -p "$state"
    touch "$mark"
  fi
}

# The host port Docker picked for a service's port; fails when the service is not running.
port() {
  address=$(compose port "$1" "$2" 2>/dev/null || true)
  if [ -z "$address" ]; then
    echo "$1 is not running: run \`moon run local:up\` first" >&2
    exit 1
  fi
  echo "${address##*:}"
}

case "${1:-}" in
  up)
    service_keys
    token_keys
    keys
    entered_key
    model_key
    keep_port platform conductor 8080
    keep_port dex dex 5556
    keep_port app app 8080
    keep_port team-issuer issuer 8080
    dex_config
    # The app's secret file exists from the start, empty until `app-secret` writes it, since
    # Compose mounts it; readable by the app's user, as the service keys are by the units'.
    touch "$secrets/app-secret"
    chmod 0644 "$secrets/app-secret"
    weekly_prune
    case ",$(profiles)," in
      *,app,*) build_notes_web ;;
    esac
    compose up --build --detach --wait --wait-timeout 600
    # The operator's credential, printed by the install only at first start.
    compose logs --no-log-prefix conductor-install
    # The migrations, the install and OpenBao's preparation have done their work; their stopped
    # containers would only make the project look half up.
    compose rm --force conductor-migrate conductor-install vault-migrate openbao-init >/dev/null
    sign_in
    ;;
  ports)
    # Each assigned apart, so a service that is not running stops the script.
    platform_port=$(port conductor 8080)
    dex_port=$(port dex 5556)
    notes_port=$(port notes 8080)
    postgres_port=$(port postgres 5432)
    model_port=$(port model 8081)
    team_issuer_port=$(port issuer 8080)
    team_issuer_control_port=$(port issuer 8081)
    # The app's is kept from the first start, so it is known before the app runs.
    printf 'platform=%s\ndex=%s\napp=%s\nnotes=%s\npostgres=%s\nmodel=%s\n' \
      "$platform_port" "$dex_port" "$(cat "$secrets/app-port")" "$notes_port" "$postgres_port" \
      "$model_port"
    printf 'team-issuer=%s\nteam-issuer-control=%s\n' "$team_issuer_port" "$team_issuer_control_port"
    ;;
  app-secret)
    app_secret "${2:-}"
    ;;
  down)
    COMPOSE_PROFILES=app compose down --volumes --remove-orphans
    rm -rf "$secrets"
    ;;
  prune)
    prune
    ;;
  *)
    echo "usage: run.sh up|app-secret <project id>|ports|down|prune" >&2
    exit 2
    ;;
esac
