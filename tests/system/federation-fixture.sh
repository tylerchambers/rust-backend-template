#!/usr/bin/env bash
# Run from the checkout on Linux. No host trust-store or DB changes.
set -euo pipefail
umask 077
engine=${CONTAINER_ENGINE:-docker}
repo=$PWD
scratch=$(mktemp -d "${TMPDIR:-/tmp}/rbt-federation.XXXXXXXX")
containers=()
children=()
cleanup() {
    local status=$?
    trap - EXIT
    trap '' INT TERM
    for pid in "${children[@]}"; do kill "$pid" 2>/dev/null || true; done
    for pid in "${children[@]}"; do wait "$pid" 2>/dev/null || true; done
    for id in "${containers[@]}"; do "$engine" rm -fv "$id" >/dev/null || status=1; done
    rm -rf "$scratch"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Refuse to test an existing listener, even when it answers a readiness probe.
python3 - <<'PY'
import socket
for port in (58525, 58526, 58532, 58539, 58540, 58543):
    with socket.socket() as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(('127.0.0.1', port))
        sock.listen()
PY

create() {
    id=$("$engine" create "$@")
    containers+=("$id")
}
wait_http() {
    local deadline=$((SECONDS + 45))
    until curl --noproxy '*' -fs --max-time 2 --cacert "$scratch/ca.pem" "$1" >/dev/null; do
        (( SECONDS < deadline )) || { printf 'Readiness failed: %s\n' "$1" >&2; return 1; }
        sleep 0.2
    done
}

# Each service receives only its own test credentials. Mailpit and the IdP
# handle mailbox links and authorization codes: don't retain their logs.
export PUBLIC_ORIGIN=http://localhost:58539 ADMIN_ORIGIN=http://admin.localhost:58539
export FEDERATION_FIXTURE_ISSUER=https://127.0.0.1:58543
export MAILPIT_URL=http://127.0.0.1:58526 SMTP_PORT=58525
export TEST_OPERATOR_EMAIL=federation-operator@example.test
export PLAYWRIGHT_BROWSERS_PATH=${PLAYWRIGHT_BROWSERS_PATH:-$repo/.local/playwright}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$repo/target}
unset REDIS_URL OPERATOR_ISSUER_PASSWORD FEDERATION_CONFIG
cargo build --locked -p server -p worker -p migrate -p infrastructure --features reqwest/rustls-tls-native-roots
bun run --filter frontend --filter admin build
bun sdk/node_modules/playwright/cli.js install --only-shell chromium

openssl req -x509 -nodes -newkey rsa:2048 -days 1 -subj /CN=RBT-Fixture-CA \
    -addext basicConstraints=critical,CA:TRUE -keyout "$scratch/ca.key" -out "$scratch/ca.pem" 2>/dev/null
openssl req -new -nodes -newkey rsa:2048 -subj /CN=127.0.0.1 \
    -keyout "$scratch/issuer.key" -out "$scratch/issuer.req" 2>/dev/null
openssl x509 -req -in "$scratch/issuer.req" -CA "$scratch/ca.pem" -CAkey "$scratch/ca.key" -CAcreateserial -days 1 \
    -extfile <(printf '%s\n' 'subjectAltName=IP:127.0.0.1' 'extendedKeyUsage=serverAuth' 'basicConstraints=critical,CA:FALSE') \
    -out "$scratch/issuer.pem" 2>/dev/null
openssl pkcs12 -export -inkey "$scratch/issuer.key" -in "$scratch/issuer.pem" -name fixture \
    -out "$scratch/issuer.p12" -passout pass:fixture-only
# This file is enclosed in the private scratch directory and is copied into
# just the owned fixture container; its unprivileged UID must be able to read it.
chmod 444 "$scratch/issuer.p12"
mkdir -p "$scratch/browser/.local/share/pki/nssdb" "$scratch/browser/.pki"
ln -s ../.local/share/pki/nssdb "$scratch/browser/.pki/nssdb"
certutil -N -d "sql:$scratch/browser/.pki/nssdb" --empty-password
certutil -A -d "sql:$scratch/browser/.pki/nssdb" -n fixture -t 'C,,' -i "$scratch/ca.pem"

create --log-driver none -p 127.0.0.1:58543:8080 \
    -e 'JSON_CONFIG={"interactiveLogin":true,"httpServer":{"type":"NettyWrapper","ssl":{"keyPassword":"fixture-only","keystoreFile":"/tmp/issuer.p12","keystoreType":"PKCS12","keystorePassword":"fixture-only"}}}' \
    ghcr.io/navikt/mock-oauth2-server@sha256:2e94fb0dbc10640402305c7ff6ee1b8e233b10093492cddf1d2c6d820092c0a0
"$engine" cp "$scratch/issuer.p12" "$id:/tmp/issuer.p12"
"$engine" start "$id" >/dev/null
wait_http "$FEDERATION_FIXTURE_ISSUER/google/.well-known/openid-configuration"
create --log-driver none -p 127.0.0.1:58525:1025 -p 127.0.0.1:58526:8025 -e MP_DISABLE_VERSION_CHECK=true \
    docker.io/axllent/mailpit@sha256:23a2ef85bc50853ab3093645d1d64679afd8887e89da5e48a88940c172591a4e
"$engine" start "$id" >/dev/null
wait_http "$MAILPIT_URL/livez"
create --log-driver none -p 127.0.0.1:58532:5432 --tmpfs /var/lib/postgresql:rw \
    -e POSTGRES_DB=template -e POSTGRES_PASSWORD=local-template-test \
    docker.io/library/postgres@sha256:cac45fb483caee3668946088a1c0532db89d5285c28dbfeac889b4068296e06f
pg=$id
"$engine" start "$pg" >/dev/null
deadline=$((SECONDS + 45))
until "$engine" exec "$pg" pg_isready -h 127.0.0.1 -U postgres -d template >/dev/null; do
    (( SECONDS < deadline )) || { echo 'PostgreSQL readiness failed' >&2; exit 1; }
    sleep 0.2
done
export TEST_DATABASE_URL=postgres://postgres:local-template-test@127.0.0.1:58532/template
export DATABASE_URL=postgres://template_app:local-app-test@127.0.0.1:58532/template
DATABASE_URL=$TEST_DATABASE_URL "$CARGO_TARGET_DIR/debug/migrate"
psql=("$engine" exec -i "$pg" psql -Xq -v ON_ERROR_STOP=1 -U postgres -d template)
"${psql[@]}" -c "ALTER ROLE template_app LOGIN PASSWORD 'local-app-test'" \
    -c "ALTER ROLE template_operator_issuer LOGIN PASSWORD 'local-issuer-test'"
"${psql[@]}" < dev/seed.sql
"${psql[@]}" -v email="$TEST_OPERATOR_EMAIL" -v reason='Isolated federation test' < scripts/bootstrap-operator.sql
cargo test --locked -p infrastructure --lib federation::
cargo test --locked -p infrastructure --test federation --test federation_attempts --test work_authority

create docker.io/library/caddy@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0
"$engine" cp "$id:/usr/bin/caddy" "$scratch/caddy"
export EDGE_SITE=$PUBLIC_ORIGIN ADMIN_EDGE_SITE=$ADMIN_ORIGIN EDGE_BIND=127.0.0.1 EDGE_PORT=58539
export API_UPSTREAM=127.0.0.1:58540 BIND_ADDRESS=127.0.0.1:58540 TRUSTED_PROXIES=127.0.0.1/32
export FRONTEND_HTML_ROOT=$repo/apps/frontend/dist FRONTEND_ASSETS_ROOT=$repo/apps/frontend/dist/assets
export ADMIN_HTML_ROOT=$repo/apps/admin/dist ADMIN_ASSETS_ROOT=$repo/apps/admin/dist/assets
XDG_DATA_HOME=$scratch/data XDG_CONFIG_HOME=$scratch/config \
    "$scratch/caddy" run --config "$repo/Caddyfile" >"$scratch/edge.log" 2>&1 & children+=("$!")
export ENVIRONMENT=development MAIL_MODE=capture LOGIN_CODE_KEY
LOGIN_CODE_KEY=$(openssl rand -hex 32)
"$CARGO_TARGET_DIR/debug/worker" >"$scratch/worker.log" 2>&1 & children+=("$!")
export OPERATOR_ISSUER_PASSWORD=local-issuer-test
# Preserve the email-only customer and operator journeys before configuring any provider.
"$CARGO_TARGET_DIR/debug/server" >"$scratch/no-providers.log" 2>&1 & email_api=$!; children+=("$email_api")
wait_http "$PUBLIC_ORIGIN/ready"
HOME=$scratch/browser bun tests/system/federation-email-only.mjs
kill "$email_api"; wait "$email_api"
unset 'children[-1]'

# Native roots are enabled only in this qualification build. This per-process
# root signs the disposable IdP; certificate/hostname verification stays on.
export SSL_CERT_FILE=$scratch/ca.pem
export FEDERATION_CONFIG=$repo/tests/system/federation.toml
export FIXTURE_CLIENT_SECRET=local-fixture-client
"$CARGO_TARGET_DIR/debug/server" >"$scratch/federation.log" 2>&1 & children+=("$!")
wait_http "$PUBLIC_ORIGIN/ready"
HOME=$scratch/browser bun tests/system/federation.mjs "$scratch/edge.log" "$scratch/federation.log"
