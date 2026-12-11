#!/usr/bin/env bash
set -euo pipefail

project="rbt-integration-$(bun -p 'crypto.randomUUID()')"
compose=(docker compose -p "$project" -f compose.dev.yaml -f compose.integration.yaml --profile redis)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/rbt-integration.XXXXXXXX")
export TMPDIR="$scratch" TEST_TLS_DIR="$scratch/smtp" TEST_SMTP_CERT="$scratch/smtp/cert.pem"
export FRONTEND_RELEASE_ROOT="$scratch/frontend"
smoke=
cleanup() {
    status=$?
    trap - EXIT
    trap '' INT TERM
    if [[ -n $smoke ]]; then docker rm -f "$smoke" >/dev/null || status=1; fi
    "${compose[@]}" down --volumes --rmi local || status=1
    rm -rf "$scratch"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

assert_running() {
    if [[ $(docker inspect -f '{{.State.Running}}' "$1") != true ]]; then
        echo "$2 exited during startup" >&2
        return 1
    fi
}

wait_http() {
    local container=$1 url=$2 deadline=$((SECONDS + 30))
    until [[ $(curl -s -o /dev/null --max-time 2 -w '%{http_code}' "$url") == 200 ]]; do
        assert_running "$container" "$url"
        ((SECONDS < deadline)) || { echo "Timed out waiting for $url" >&2; return 1; }
        sleep 0.2
    done
}

wait_worker() {
    local container=$1 deadline=$((SECONDS + 30))
    until docker logs "$container" >"$scratch/worker.log" 2>&1 && grep -Fq 'worker.ready' "$scratch/worker.log"; do
        assert_running "$container" worker
        ((SECONDS < deadline)) || { echo 'Timed out waiting for worker.ready' >&2; return 1; }
        sleep 0.2
    done
}

mkdir "$TEST_TLS_DIR" "$FRONTEND_RELEASE_ROOT"
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=localhost \
    -addext subjectAltName=DNS:localhost -addext basicConstraints=critical,CA:FALSE \
    -addext extendedKeyUsage=serverAuth -keyout "$TEST_TLS_DIR/key.pem" -out "$TEST_SMTP_CERT"
chmod 755 "$TEST_TLS_DIR"
chmod 644 "$TEST_TLS_DIR/key.pem" "$TEST_SMTP_CERT"
just frontend-bundle "$scratch/bundle"
just admin-bundle "$scratch/bundle"
operator=("${compose[@]}" run --rm --no-deps -T --user "$(id -u):$(id -g)")
"${operator[@]}" -v "$scratch/bundle:/bundle:ro" release-test python3 - /srv/frontend frontend-v0.0.1 --bundle-dir /bundle < scripts/activate-frontend.py
"${operator[@]}" -v "$scratch/bundle:/bundle:ro" release-test python3 - /srv/frontend admin-v0.0.1 --bundle-dir /bundle < scripts/activate-frontend.py
"${compose[@]}" build migrate api worker
"${compose[@]}" up -d --wait --wait-timeout 60 postgres mailpit redis edge
pg=$("${compose[@]}" port postgres 5432)
smtp=$("${compose[@]}" port mailpit 1025)
mail=$("${compose[@]}" port mailpit 8025)
redis=$("${compose[@]}" port redis 6379)
private=$("${compose[@]}" port mailpit 8080)
edge=$("${compose[@]}" ps -q edge)
edge_address=$("${compose[@]}" port edge 8080)
edge_ip=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$edge")
export TRUSTED_PROXIES="${edge_ip:?missing edge bridge IP}/32" PRIVATE_API_ORIGIN="http://$private"
export PUBLIC_ORIGIN="http://localhost:${edge_address##*:}"
export ADMIN_ORIGIN="http://admin.localhost:${edge_address##*:}"
export TEST_DATABASE_URL="postgres://postgres:local-template-test@$pg/template"
export DATABASE_URL="postgres://template_app:local-app-test@$pg/template"
export OPERATOR_ISSUER_PASSWORD="local-issuer-test"
export SMTP_PORT="${smtp##*:}" MAILPIT_URL="http://$mail" TEST_REDIS_URL="redis://$redis"
unset REDIS_URL
wait_http "$edge" "$PUBLIC_ORIGIN/"
bun tests/system/edge.mjs offline
bash tests/system/portal-migration-owner.sh "${compose[@]}" exec -T postgres psql -U postgres -d template

"${compose[@]}" run --rm --no-deps migrate
"${compose[@]}" run --rm --no-deps migrate
"${compose[@]}" exec -T postgres psql -U postgres -d template -v ON_ERROR_STOP=1 -c "ALTER ROLE template_app LOGIN PASSWORD 'local-app-test'"
"${compose[@]}" exec -T postgres psql -U postgres -d template -v ON_ERROR_STOP=1 -c "ALTER ROLE template_operator_issuer LOGIN PASSWORD 'local-issuer-test'"
"${compose[@]}" exec -T postgres createdb -U postgres -T template seed_test
export TEST_OPERATOR_EMAIL=portal-operator@example.test
"${compose[@]}" exec -T postgres psql -X -U postgres -d template -v ON_ERROR_STOP=1 \
    -v email="$TEST_OPERATOR_EMAIL" -v reason='Integration portal journey' < scripts/bootstrap-operator.sql
pg_container=$("${compose[@]}" ps -q postgres)
TEST_POSTGRES_CONTAINER="$pg_container" bun test tests/system/seed.integration.test.mjs tests/system/disable-user.integration.test.mjs
"${compose[@]}" exec -T postgres psql -U postgres -d template -v ON_ERROR_STOP=1 < dev/seed.sql
cargo test --locked --workspace --exclude domain --exclude application

smoke=$("${compose[@]}" run -d --no-deps -e PUBLIC_ORIGIN=https://smoke.example.test -e ADMIN_ORIGIN=https://admin.smoke.example.test \
    -e ENVIRONMENT=production -e MAIL_MODE=smtp -e SMTP_HOST=mailpit \
    -e OPERATOR_ISSUER_PASSWORD= \
    -e CAPTCHA_PROVIDER=hcaptcha -e CAPTCHA_SITE_KEY=smoke-site-key -e CAPTCHA_SECRET=smoke-secret \
    -e LOGIN_CODE_KEY="$(openssl rand -hex 32)" \
    -e SMTP_USERNAME=capture -e SMTP_PASSWORD=capture -e SMTP_FROM=login@example.test api)
wait_http "$smoke" "$PRIVATE_API_ORIGIN/ready"
docker stop "$smoke" >/dev/null
docker rm "$smoke" >/dev/null
smoke=

"${compose[@]}" up -d --no-deps --no-build api worker
api=$("${compose[@]}" ps -q api)
worker=$("${compose[@]}" ps -q worker)
wait_http "$api" "$PUBLIC_ORIGIN/ready"
wait_worker "$worker"
bun tests/system/edge.mjs online
COPYFILE_DISABLE=1 tar -cf - scripts/activate-frontend.py tests/system/frontend_release.py |
    "${operator[@]}" release-test sh -ec 'tar -xf -; exec python3 tests/system/frontend_release.py'
[[ $("${compose[@]}" ps -q api) == "$api" && $("${compose[@]}" ps -q worker) == "$worker" && $("${compose[@]}" ps -q edge) == "$edge" ]] || { echo 'Frontend activation replaced a container' >&2; exit 1; }

"${compose[@]}" up -d --force-recreate --no-deps --no-build worker
replacement=$("${compose[@]}" ps -q worker)
[[ -n $replacement && $replacement != "$worker" && $("${compose[@]}" ps -q api) == "$api" && $("${compose[@]}" ps -q edge) == "$edge" ]] || { echo 'Expected only the worker to be replaced' >&2; exit 1; }
[[ $(curl -s -o /dev/null --max-time 3 -w '%{http_code}' "$PUBLIC_ORIGIN/ready") == 200 ]] || { echo 'API lost readiness on worker replacement' >&2; exit 1; }
wait_worker "$replacement"
bun test sdk/tests
export PLAYWRIGHT_BROWSERS_PATH="$PWD/.local/playwright"
bun sdk/node_modules/playwright/cli.js install --only-shell chromium
bun tests/system/frontend.mjs
bun tests/system/browser.mjs
bun tests/system/lifecycles.mjs
bun test tests/system/platform.integration.test.mjs
bun test tests/system/platform-catalog.integration.test.mjs
bun tests/system/admin.mjs
docker logs "$api" >"$scratch/server.log" 2>&1
docker logs "$replacement" >"$scratch/worker.log" 2>&1
bun tests/system/observability.mjs "$scratch/server.log" "$scratch/worker.log"
