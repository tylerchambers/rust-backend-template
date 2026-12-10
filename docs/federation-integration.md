# Qualifying federation locally

From the repository root on Linux:

```sh
bun install --frozen-lockfile
CONTAINER_ENGINE=podman bash tests/system/federation-fixture.sh
```

Omit `CONTAINER_ENGINE=podman` to use Docker, as CI does. Prerequisites are the pinned Rust and Bun toolchains, OpenSSL, curl, Python 3, `certutil` (NSS tools), and Chromium system libraries as in [CONTRIBUTING.md](../CONTRIBUTING.md). No system trust-store change, live provider account, pre-existing database, or privileged container is needed. `PLAYWRIGHT_BROWSERS_PATH` can point to a previously installed copy of the pinned browser.

| Loopback port | Purpose |
| --- | --- |
| `58532` | New PostgreSQL 19 cluster, database `template` |
| `58525` / `58526` | Mailpit SMTP / test inbox |
| `58539` | Production Caddyfile, `http://localhost:58539` (customer), `http://admin.localhost:58539` (operator) |
| `58540` | Private API |
| `58543` | Local HTTPS IdP on `127.0.0.1`, a different site from the app |

The runner refuses occupied ports. It does not attach to an existing service or use an inherited database URL. It migrates and seeds only the database it created. The API and worker use `template_app`; only the API gets the separate operator issuer password. PostgreSQL-only qualification also uses the migration owner for fixture setup and restricted roles for application operations. Containers are removed by their allocated IDs, and browser and service credentials are temporary. Never run callback tracing, log URLs containing credentials, or retain browser storage state in CI artifacts.

## What the gate exercises

- Email-only customer and operator sign-in through the real edge with independent host cookies. The existing `just integration` still owns the full release-image, workspace and operator portal suites.
- A maintained external test IdP ([mock-oauth2-server](https://github.com/navikt/mock-oauth2-server)) issues signed tokens for distinct public and work issuers. [The test registration file](../tests/system/federation.toml) selects the generic OIDC adapter for both. The qualification build enables reqwest's native-root loader so only this API process and the disposable Chromium profile trust the fixture CA. Certificate, hostname, issuer, signature, audience, nonce, CSRF, cookie and PKCE validation remain enabled. Requests use the real server and Caddy, not intercepted application responses.
- A first and repeat public login, review in the initiating browser, mailbox proof, organization test and enforcement, scoped work login, invitation enrollment vs. explicit acceptance, immediate member removal, and checks for callback material in the final URL and service logs.
- GitHub’s button is rendered from the catalog. The browser never visits GitHub; the Rust adapter fixture exercises the token and user endpoints, private email and a renamed handle. Local fixtures do not establish live-provider interoperability.
