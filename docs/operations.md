# Operations

## Publish a component

Tag the exact `main` commit that passed CI. Each component has its own version sequence: `frontend-vX.Y.Z`, `api-vX.Y.Z`, `worker-vX.Y.Z` or `migrate-vX.Y.Z`. For example, with `GREEN_SHA` set to the reviewed commit:

```sh
git tag api-v1.2.0 "$GREEN_SHA"
git push origin refs/tags/api-v1.2.0
```

A frontend tag publishes `frontend.tar.gz` and its SHA-256 checksum to the tag's GitHub Release. A Rust tag publishes one amd64/arm64 image at `ghcr.io/<lowercase-owner>/<lowercase-repo>-<component>:vX.Y.Z`. Record the manifest digest from the release workflow summary and deploy `ghcr.io/<lowercase-owner>/<lowercase-repo>-<component>@sha256:<manifest-digest>`, not the version tag or a platform-specific digest. Publishing does not deploy anything.

## Provision the reference Linux host

Use a dedicated PostgreSQL database and cluster. Point public DNS at Caddy and allow inbound TCP 80 and 443 (UDP 443 for HTTP/3). Allow outbound ACME, database, SMTP and, from the API if configured, Redis traffic. Do not publish the database or API port. Create the external bridge once, after checking that the subnet is free:

```sh
docker network create --driver bridge --subnet 172.30.0.0/28 --ip-range 172.30.0.8/29 rbt-edge
export FRONTEND_RELEASE_ROOT=/srv/rbt/frontend
sudo install -d -m 0755 -o "$(id -un)" -g "$(id -gn)" "$FRONTEND_RELEASE_ROOT"
```

Keep the release root on one filesystem, writable only by the operator. Caddy mounts the parent directory read-only, not the target of `current`. Only the edge and API projects use `rbt-edge`; neither project owns its lifecycle. Caddy (`172.30.0.2`) overwrites `X-Client-IP` with the direct TCP peer and proxies to `api-edge:8080` (`172.30.0.3`). The API trusts only `172.30.0.2/32`. Do not add a CDN or another proxy hop without reviewing that trust boundary. Scrape `/metrics` and `/metrics/http` from a trusted private collector at `api-edge:8080`; both return 404 at the public edge.

## Deploy with Docker Compose

From the repository root, use the matching file for each deployment. Supply only that project's section of [`.env.example`](../.env.example) from your deployment system. The examples below use separate mode-0600 env files outside the checkout and assume the shell has no conflicting exported variables. `PUBLIC_ORIGIN` is the same external HTTPS origin for edge, API and worker. Edge needs only the origin and release root. It can start before the API:

```sh
docker compose --env-file /etc/rbt/edge.env -f compose.yaml up -d
```

Set both database URLs to the certificate hostname with `sslmode=verify-full`. SQLx uses rustls with WebPKI roots. For a private CA, add a read-only PEM mount to each database client's project and append `&sslrootcert=/path/in/container/ca.pem` to its URL. Caddy's certificate is unrelated to database TLS.

Serialize migrations and back up the database before running a migration required by a new writer. Only this invocation needs `MIGRATION_DATABASE_URL` (owner credential) and `MIGRATE_IMAGE`:

```sh
docker compose --env-file /etc/rbt/migrate.env -f compose.migrate.yaml config --quiet
docker compose --env-file /etc/rbt/migrate.env -f compose.migrate.yaml run --rm migrate
```

Proceed only on success. On first installation migration 2 creates `template_app` with `NOLOGIN`. In `psql` connected as the database administrator to the application database, set the credential interactively, then enable login:

```sql
\password template_app
ALTER ROLE template_app LOGIN;
```

Put that restricted credential in the runtime `DATABASE_URL`, never the owner credential. The following commands are separate operations. To release just one service, update only its image digest and run only its command. Neither runs migrations or restarts the other:

```sh
docker compose --env-file /etc/rbt/api.env -f compose.api.yaml up -d --pull always api
docker compose --env-file /etc/rbt/worker.env -f compose.worker.yaml up -d --pull always worker
```

Use `config --quiet`, `ps -a` and `logs` with the same `--env-file` and `-f` as the service you're inspecting. Check `/ready` at the public origin; `/health` checks just the HTTP process. To roll back API or worker, restore its previous digest and repeat its `up` command. A binary rollback cannot undo destructive schema changes. Sequence releases so old and new processes agree on the database schema, queued River payloads and browser API throughout the rollout.

Caddy redirects HTTP to HTTPS, renews certificates and negotiates zstd/gzip. Keep its `/data` and `/config` volumes; protect `/data` backups as private keys. Do not use `down -v` for routine restarts.

## Activate or roll back a frontend

Download from the trusted repository's published tag into a fresh directory. From the checkout, with `FRONTEND_RELEASE_ROOT` set to the edge's host directory and Python 3.12+ installed:

```sh
tag=frontend-v1.2.0
download=$(mktemp -d)
gh release download "$tag" -D "$download" -p frontend.tar.gz -p frontend.tar.gz.sha256 &&
  python3 scripts/activate-frontend.py "$FRONTEND_RELEASE_ROOT" "$tag" --bundle-dir "$download"
```

The helper verifies the checksum before extraction. It installs the complete assets under `assets/` without replacing existing bytes, preserves the HTML and assets in `releases/<tag>/`, then atomically renames a relative symlink over `current`. It refuses to reinstall a tag or publish different bytes at an existing asset path. Concurrent activations take the same filesystem lock. Keep prior releases and shared assets: a browser with older HTML may still request them. To switch back to a previously installed tag:

```sh
python3 scripts/activate-frontend.py "$FRONTEND_RELEASE_ROOT" frontend-v1.1.0
```

Neither operation calls Docker. On an object store or CDN, upload immutable hashed assets first and replace the entry HTML last. Serve the browser routes listed in [`Caddyfile`](../Caddyfile) with `no-cache`; cache only successful hashed asset responses as immutable for one year. Preserve the same-origin backend routes and static security headers.

## Runtime configuration

| Variable | Contract |
|---|---|
| `DATABASE_URL` | Runtime role must be nonowner, nonsuperuser and NOBYPASSRLS. Dedicated PostgreSQL cluster/database. |
| `PUBLIC_ORIGIN` | Canonical origin, no credentials/path/query/fragment. HTTPS in production. |
| `BIND_ADDRESS` | Listener; default `127.0.0.1:8080`. |
| `TRUSTED_PROXIES` | Optional comma-separated IP/CIDR allowlist for `X-Client-IP` source admission; unset ignores all forwarded headers. |
| `SESSION_COUNTRY_DB` | Optional API-local path to a GeoIP2 or GeoLite2 Country `.mmdb` file. Mount it read-only, keep it up to date, and restart the API after replacing it. |
| `ENVIRONMENT` | `development` alone allows loopback HTTP/capture. Other values retain production restrictions. |
| `MAIL_MODE` | `smtp` in production; `capture` only for local development. |
| `LOGIN_CODE_KEY` | API and worker must share a 32-byte secret encoded as 64 hex characters. Generate it with `openssl rand -hex 32` and keep it outside PostgreSQL in your deployment secrets. Rotating the key invalidates pending sign-in codes, but not their links or existing sessions. |
| `SMTP_HOST`, `SMTP_USERNAME`, `SMTP_PASSWORD`, `SMTP_FROM` | Production SMTP on port 587 with verified STARTTLS. API and worker reject an invalid sender mailbox at startup. Credentials stay in deployment secrets, never Git/logs. |
| `SMTP_PORT` | Development loopback capture port; default 1025. |
| `REDIS_URL` | Optional; omit to use PostgreSQL-only authority and rate limits. |

Keep DSNs out of interactive shell history and logs. `docker compose config` without `--quiet` prints resolved secrets. The development credentials in `justfile` and `compose.dev.yaml` are for local use only.

## Migration and rollback

1. Back up PostgreSQL with the operator's established backup tool and verify restoration in an isolated environment.
2. Serialize deployment migrations. Set `DATABASE_URL` to the deployment credential and run `just migrate` from a checkout, or use the `migrate` Compose service. SQLx owns application checksums and locking; River owns its independent schema. Both migrators ship in the executable.
3. Start API and worker using the restricted role. Startup rejects owner/superuser/BYPASSRLS credentials. Do not run migrations in replicas.
4. Gate traffic on `/ready`; `/health` is process liveness only.
5. Do not rewrite applied migrations. This template has never deployed and does not qualify a historical old/current executable pair. Before a real deployment, define supported rolling-upgrade/rollback behavior and verify it against the actual revisions and retained data.

There are no destructive down migrations. A contract/drop migration requires a new compatibility plan and backup/restore exercise. Applied SQL files remain immutable. Migration 2 creates the cluster role `template_app`; a second installation sharing a cluster where that role already exists is not supported by this template's current provisioning boundary. Use a dedicated cluster rather than editing checksums or catching unrelated DDL errors. Migration 7 repairs the prior revision's missing River runtime grants.

The admin-flag migration converts local memberships and invitations:
`owner` and `admin` become `is_admin=true`; `member` and `viewer` become
`false`. Former viewers can now write projects. Restart the API and worker
with the updated client; the old role-based contract is not supported.

## Authentication and incident response

- Opening an emailed link signs the browser in immediately. The app removes the token from the address bar and submits it by POST. A plain HTTP preview cannot redeem it, but a mail scanner that runs the app’s JavaScript may use it before the recipient. Request a fresh email in that case.
- Each sign-in email contains a link with a 256-bit random token and a six-digit code. They expire together after ten minutes. Requesting a new email replaces both credentials; using either consumes both. PostgreSQL stores a SHA-256 digest of the token and a keyed HMAC-SHA256 tag for the code. A GET cannot sign anyone in. The CSRF-protected `POST /v1/auth/confirm` accepts either `{"token":"…"}` or `{"email":"person@example.test","code":"012345"}`.
- Administrative actions require a valid session and admin membership in the target organization. They do not require separate email verification. The browser asks for confirmation before sending the mutation.
- Sessions: seven-day absolute and thirty-minute idle expiry. Session listing, rotation, targeted revocation, and account-wide revocation each validate the live session and enabled account in one transaction. Rotation retires the old authentication token but preserves a revocation-only lineage handle. Subsequent targeted revocations preserve the original revocation time and do not duplicate the audit event. Revoking all sessions or the current session clears `__Host-session`. Disabled users cannot authenticate or rotate credentials. Periodic cleanup prunes `magic_links`, `auth_limits`, and expired or revoked `sessions` (cascading `session_revocation_handles`) older than one day while retaining `identity_audit`.
- Session details record the browser/device label and, when a local country database is configured, the estimated country at sign-in. The lookup uses the same trusted client address as source admission. The session stores neither the raw user agent nor the IP address. Existing sessions and addresses without a country match show no location.
- Each source gets 120 sign-in and email-change requests or confirmations per fifteen minutes, independent of its budget of 300 other writes. Login issuance and email-change requests share a PostgreSQL budget of five per recipient mailbox per fifteen minutes. Login confirmations have a separate five-attempt budget. Invitation issuance allows 20 per organization and five per recipient per fifteen minutes after admin authorization. Configured Redis adds fail-closed limits; the PostgreSQL budgets apply with or without Redis.
- Starting an email change or deleting an account requires a sign-in within the last ten minutes; rotating a session does not count. Only one unexpired email change is allowed per account. The code goes to the new mailbox and must be used in the session that requested it. An expired request frees the account to start another. Confirmation signs out every session.
- Changing or deleting an account revokes pending invitations to the old address. Historical invitations retain the address, and audit records retain the opaque user ID. Deletion also removes memberships and is refused if it would leave an organization without an active admin. A later sign-in at the released address creates a new account.
- Account deletion lists the caller's sole-admin organizations, including archived ones. A sole member can permanently delete their organization and its projects from this review after confirming. An organization with other members must keep an active admin; restore it first if needed, then appoint one in Settings.

Never enable raw SQL bind logging, request-body logging or SMTP error display. Keep mailboxes, cookies, tokens, codes, keys, DSNs and sign-in URLs out of logs.

### Disable a compromised account

Confirm the database and the user's immutable UUID against the incident record. Use an operator `psql` service configured for that database with verified TLS and credentials outside the command line. The role needs to read the target identity and sessions and update `users.disabled` and `sessions.revoked_at`; it does not need superuser access. From the checkout:

```sh
PGSERVICE=rbt-incident psql -X -v user_id="$USER_ID" -f scripts/disable-user.sql
```

The script locks that identity, disables it and revokes every unrevoked session in one transaction. A missing UUID or lock timeout stops the script without committing. A retry keeps the original revocation times and does not duplicate audit events. Record the returned UUID and count in the incident record. Containment also blocks a sole admin; arrange another trusted admin for affected organizations rather than keeping a compromised account active.

## River

River 0.6.0 owns fetching, concurrency, retries, leader election, stuck-job rescue and schedules. Default queue concurrency is four. Cleanup runs on leader startup and hourly. River's default job timeout is one minute; rescue eligibility adds its one-hour safety interval, and its rescuer polls periodically. Do not mistake that default for immediate failover.

`jobs.rs` integration tests kill a real worker subprocess while its projection write is blocked, advance only that fixture's persisted attempt timestamp, start a replacement worker and require River's rescue error plus attempt two and one projection row. A second test forces delivery failure and advances only the fixture's scheduled retries, requiring five recorded attempts and terminal `discarded`. Test timestamp advancement accelerates library policy; it does not replace production leasing or retry code.

Project search reads River's name index; new and renamed projects may take time to appear. Active and archived projects are searched separately. A lost SMTP connection after acceptance can cause duplicate invitation emails on retry. A fresh delivery replaces the mailbox's earlier sign-in link and code. It does not change membership. Delivery skips accepted, declined, revoked and expired invitations. For discarded jobs, inspect the job ID, kind, attempt and safe failure category, repair the dependency and use reviewed River operations.

## Observability

- JSON stderr events contain server-generated request IDs and matched route templates, never raw URLs.
- Application actor context carries the request ID into tenant audit rows and durable project/invitation payloads. Worker tracing spans restore it with the job ID, kind and attempt.
- `/metrics/http`: requests, authentication/authorization denials, rate-limited authentication, aggregate request duration.
- `/metrics`: queue depth/lag, retryable/discarded jobs, retained attempt retries, DB pool size/idle slots; when enabled, Redis requests/errors/aggregate latency.
- These are process counters and database gauges, not a historical telemetry store. Scrape both metrics routes privately. Alert on sustained readiness failures, growing due-job lag, discarded jobs, Redis errors and exhausted pool idle capacity. Tracing is implemented; no OTLP collector/exporter is deployed.

API requests have a deadline; production pools have acquire, statement, lock and idle-transaction timeouts. SMTP operations are bounded. SIGINT/SIGTERM drain the API and stop River. The example deployment runs the API and worker as nonroot with a read-only filesystem, dropped capabilities and no-new-privileges.

## Dependency and image checks

The build checks each release ELF for a program interpreter (`PT_INTERP`) and shared libraries (`DT_NEEDED`) before copying it into the Distroless static nonroot image. SQLx's PostgreSQL driver and Lettre's SMTP transport use rustls/ring; neither needs libpq or OpenSSL at runtime. No image contains browser files.

For a local build, `docker buildx build --build-arg COMPONENT=api --load -t api:inspect .` followed by `docker image inspect api:inspect --format '{{.Os}}/{{.Architecture}} {{.Size}} bytes'` reports the local image size. To audit the binary independently, copy `/usr/local/bin/service` out of a stopped container with `docker cp` and inspect it with `readelf -lW` and `readelf -dW` on the host. No inspection tools belong in the runtime image.

`just audit` checks Rust and Bun advisories; `deny.toml` defines Rust license, source and version policies. `just integration` probes the packaged server's readiness. Neither check scans or signs the image.
