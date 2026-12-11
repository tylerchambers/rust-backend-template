compose := "docker compose -f compose.dev.yaml"
dev_edge_port := "58039"
dev_origin := "http://localhost:" + dev_edge_port
dev_admin_origin := "http://admin.localhost:" + dev_edge_port
dev_api := "127.0.0.1:58040"
biome := "bun sdk/node_modules/@biomejs/biome/bin/biome check --error-on-warnings"
export CARGO_TARGET_DIR := justfile_directory() / "target"
export RUSTUP_AUTO_INSTALL := "0"
export RUSTUP_TOOLCHAIN := `awk -F '"' '/^channel =/ { print $2 }' rust-toolchain.toml`

# Prefer the pinned checkout tool, if present, for recipes and their child processes.
export PATH := `if [ -x .local/bun/node_modules/.bin/bun ] && [ "$(.local/bun/node_modules/.bin/bun --version)" = "$(cat .bun-version)" ]; then printf '%s:' "$PWD/.local/bun/node_modules/.bin"; fi; printf '%s' "$PATH"`

default:
    @just --list

# Run checks by scope: `just check backend|frontend|db|all` (default: backend + frontend).
check scope="":
    #!/usr/bin/env bash
    set -eu
    case "{{scope}}" in
        backend|frontend|db) just check-{{scope}} ;;
        "") just check-backend && just check-frontend ;;
        all) just check-backend && just check-frontend && just check-db ;;
        *) echo "usage: just check [backend|frontend|db|all]" >&2; exit 2 ;;
    esac

# Backend quality checks and unit tests. No Docker or live advisory scans.
check-backend: _install (_contract "check")
    cargo fmt --all --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo test --locked -p domain -p application -p bootstrap
    cargo test --locked -p api --lib --test contract
    bun test tests/workspace.test.mjs

# Frontend and SDK checks: lint, types and unit tests.
check-frontend: _install
    {{biome}} sdk apps/frontend apps/admin packages/ui scripts/build-browser.ts tests package.json tsconfig.browser.json
    bun run --cwd sdk check
    bun run --cwd packages/ui check
    bun run --cwd apps/frontend check
    bun run --cwd apps/admin check
    bun test apps/frontend/tests apps/admin/tests sdk/tests/csrf.test.ts

# STARTTLS delivery stays with `just integration`: the development mailpit has no TLS endpoint.
# Backend adapter and API tests against the development services; starts them via _deps.
check-db: _deps
    #!/usr/bin/env bash
    set -eu
    # Ports pinned by compose.dev.yaml.
    export TEST_DATABASE_URL="postgres://postgres:local-template-test@127.0.0.1:55439/template"
    export DATABASE_URL="postgres://template_app:local-app-test@127.0.0.1:55439/template"
    export OPERATOR_ISSUER_PASSWORD="local-issuer-test"
    export TEST_REDIS_URL="redis://127.0.0.1:56379" SMTP_PORT="51029"
    cargo test --locked -p infrastructure -p api -- --skip production_smtp_requires_verified_starttls_and_delivers_to_capture

_install:
    @test "$(bun --version)" = "$(cat .bun-version)" && test "$(bun -p 'require("./package.json").packageManager')" = "bun@$(cat .bun-version)" || { echo "Install Bun $(cat .bun-version); .bun-version and packageManager must agree." >&2; exit 1; }
    bun install --frozen-lockfile

# Start the native API, worker and loopback static edge. Ports pinned by compose.dev.yaml.
dev: _build _deps
    #!/usr/bin/env bash
    set -eu
    echo "Workspace: {{dev_origin}} | portal: {{dev_admin_origin}} | email: http://127.0.0.1:58029 | Ctrl-C to quit"
    export PUBLIC_ORIGIN={{quote(dev_origin)}} ADMIN_ORIGIN={{quote(dev_admin_origin)}}
    export EDGE_SITE="$PUBLIC_ORIGIN" ADMIN_EDGE_SITE="$ADMIN_ORIGIN" EDGE_PORT={{dev_edge_port}} EDGE_BIND=127.0.0.1
    export BIND_ADDRESS={{quote(dev_api)}} API_UPSTREAM={{quote(dev_api)}} TRUSTED_PROXIES=127.0.0.1/32
    export FRONTEND_HTML_ROOT="$PWD/apps/frontend/dist" FRONTEND_ASSETS_ROOT="$PWD/apps/frontend/dist/assets"
    export ADMIN_HTML_ROOT="$PWD/apps/admin/dist" ADMIN_ASSETS_ROOT="$PWD/apps/admin/dist/assets"
    export DATABASE_URL="postgres://template_app:local-app-test@127.0.0.1:55439/template" ENVIRONMENT=development MAIL_MODE=capture SMTP_PORT="51029"
    # Local checkbox CAPTCHA: no vendor scripts, keys or network. Refused outside development.
    export CAPTCHA_PROVIDER=simulated CAPTCHA_CSP_SOURCES=
    export LOGIN_CODE_KEY="$(openssl rand -hex 32)"
    # `_deps` provisions this local login; without it the portal cannot sign in.
    export OPERATOR_ISSUER_PASSWORD="local-issuer-test"
    unset REDIS_URL
    exec bun run --parallel dev:edge dev:server dev:worker

_build: _install
    bun run --filter frontend --filter admin build
    cargo build --locked -p server --bin server
    cargo build --locked -p worker --bin worker

# Start local services, migrate, and provision separate runtime and API issuer logins.
_deps:
    {{compose}} --profile redis up -d --wait --wait-timeout 60 postgres mailpit redis
    DATABASE_URL="postgres://postgres:local-template-test@127.0.0.1:55439/template" cargo run --locked -p migrate --bin migrate
    {{compose}} exec -T postgres psql -U postgres -d template -v ON_ERROR_STOP=1 -c "ALTER ROLE template_app LOGIN PASSWORD 'local-app-test'"
    {{compose}} exec -T postgres psql -U postgres -d template -v ON_ERROR_STOP=1 -c "ALTER ROLE template_operator_issuer LOGIN PASSWORD 'local-issuer-test'"

# Stop the development services; keep the database for next time.
down:
    {{compose}} stop postgres mailpit

# Load the example organizations into this Compose database.
seed: _deps
    {{compose}} exec -T postgres psql -U postgres -d template -v ON_ERROR_STOP=1 < dev/seed.sql

# Watch both browser apps while the API is running.
frontend: _install
    bun run --filter frontend --filter admin dev

# Build and package a static release. No database, API or Rust toolchain required.
frontend-bundle output_directory: (_browser-bundle "frontend" output_directory)

# Build and package only the operator portal.
admin-bundle output_directory: (_browser-bundle "admin" output_directory)

_browser-bundle workspace output_directory: _install
    #!/usr/bin/env bash
    set -eu
    out={{quote(output_directory)}}
    app={{quote(workspace)}}
    bun run --filter "$app" build
    mkdir -p "$out"
    COPYFILE_DISABLE=1 tar -czf "$out/$app.tar.gz" -C "apps/$app/dist" index.html assets
    cd "$out"
    if command -v sha256sum >/dev/null; then sha256sum "$app.tar.gz"; else shasum -a 256 "$app.tar.gz"; fi > "$app.tar.gz.sha256"

# Apply safe formatting fixes.
fmt: _install
    cargo fmt --all
    {{biome}} --write sdk apps/frontend apps/admin packages/ui scripts/build-browser.ts tests package.json tsconfig.browser.json

# Live dependency checks: CI on dependency changes and on a schedule.
audit: _install
    bun audit
    cargo install --locked --version '=0.22.2' --root .local/tools cargo-deny
    .local/tools/bin/cargo-deny --locked check --deny warnings

# DATABASE_URL must be the deployment/migration credential, not the runtime role.
migrate:
    cargo run --locked -p migrate --bin migrate

# Update both checked-in contract artifacts after successful generation.
openapi: _install (_contract "write")

_contract mode:
    #!/usr/bin/env bash
    set -eu
    mkdir -p "$CARGO_TARGET_DIR"
    tmp=$(mktemp -d "$CARGO_TARGET_DIR/contract.XXXXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    cargo run --locked --quiet -p api --bin openapi > "$tmp/openapi.json"
    bun run --cwd sdk generate.ts "$tmp/openapi.json" "$tmp/schema.d.ts"
    if [[ {{quote(mode)}} == write ]]; then
        mv "$tmp/openapi.json" openapi.json
        mv "$tmp/schema.d.ts" sdk/src/schema.d.ts
    else
        cmp openapi.json "$tmp/openapi.json"
        cmp sdk/src/schema.d.ts "$tmp/schema.d.ts"
    fi

# Run each product journey once, against disposable services isolated from development.
integration:
    bash tests/system/integration.sh
