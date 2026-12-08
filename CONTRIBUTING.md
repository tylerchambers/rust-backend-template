# Contributing

Use the [README](README.md#quick-start) to set up the toolchain. Run recipes
from the checkout.

| Command | When to use it |
| --- | --- |
| `just fmt` | Apply formatting before review. |
| `just check [backend\|frontend\|db\|all]` | Check one scope (default: backend + frontend). Backend covers formatting, Clippy, crate boundaries, unit tests and generated-contract drift; frontend covers Biome, TypeScript and unit tests; `db` runs the adapter and API tests against the disposable development services in Docker. Only `db` and `all` need Docker or modify local state. |
| `just openapi` | After changing a Rust API definition, regenerate `openapi.json` and the SDK declarations. Review and commit both outputs with the change. |
| `just integration` | Test migrations, permissions and transactions against disposable services. Run SDK and browser journeys through Caddy against the release images; exercise frontend rollback and worker replacement. |
| `just audit` | Check Rust advisories, licenses and sources with cargo-deny, and workspace dependencies with Bun audit. The recipe installs its pinned cargo-deny in the checkout. |

Integration uses a separate Compose project and database from `just dev`.
It needs Docker with Buildx and Compose 2.24.4 or later, OpenSSL 1.1.1 or later,
curl and the system libraries for Playwright Chromium. The recipe installs the pinned
headless browser under `.local/playwright`. On a minimal Ubuntu runner, use the
Node.js LTS version in [`.node-version`](.node-version) to install Chromium's system libraries:

```sh
bun install --frozen-lockfile
node sdk/node_modules/playwright/cli.js install-deps chromium
```

GitHub Actions runs `just check` and `just integration` on pull requests.
The separate audit workflow runs on dependency changes and weekly.

## Changes to the backend

- Keep business rules in domain and application. HTTP translates requests;
  infrastructure owns SQL, locks and RLS. See the [architecture](docs/adr-001.md).
- In every Rust crate, set `[lints] workspace = true`. Keep lint exceptions
  narrow and explain them with `#[expect(..., reason = "...")]`.
- Add a regression test for changed behavior. Use a real database for
  transaction and RLS claims and a browser for cookie and confirmation flows.
- Never rewrite an applied migration or hand-edit a generated contract.
  Keep credentials, raw tokens and personal databases out of tests and logs.
