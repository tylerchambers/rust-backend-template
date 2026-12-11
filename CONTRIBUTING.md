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

## Adding an administrative resource

Use projects as the reference for a resource with a lifecycle. Decide which
fields an operator needs and which transitions are permitted. Avoid a table
dump or generic update endpoint. Never include credentials or session tokens.

1. In `application::platform`, add the read projection and methods to
   `PlatformRead`. If there is a privileged write, give it an explicit
   `PlatformCommand` and reuse the existing domain transition and invariants.
2. Implement the query or command in the PostgreSQL adapter. Check the live
   operator in the same transaction as the operation. Keep cross-tenant access
   scoped to that operation; don't grant the runtime role `BYPASSRLS` or turn
   off tenant policies. Bound lists to 50, search on the server and return a
   stable order for cursor pagination. For a write, check the reviewed version
   where applicable and commit its audit event and any required jobs with it.
3. Add the `/v1/admin` route, DTO and OpenAPI operation in `crates/api`. Take
   the operator cookie, not a customer actor. Exact-Origin and CSRF checks and
   their OpenAPI parameters come from `crates/api/src/transport.rs`; don't
   annotate them per handler. Run `just openapi` and commit the contract and
   SDK declarations.
4. Add the response schema, queries, routes and table columns in `apps/admin`.
   Use shared presentation components; keep relationships, confirmation
   dialogs, reasons and pending/error states in the feature. Add deep links to
   the admin host's route allowlist in `Caddyfile`, not to the customer host.
5. Test through the restricted database role: anonymous, customer and revoked
   sessions cannot read or mutate the resource; an active operator can reach the
   intended tenants. Verify rejected writes leave no partial state, successful
   writes record the operator and reason, and customer isolation still holds.
   Exercise filtering, paging and the confirmation flow in the portal tests.

## Frontend component ownership

`packages/ui` (`@repo/ui`) owns shadcn primitives, design tokens, typography,
light and dark themes, and presentation patterns used by the apps. Import from
the package, for example `@repo/ui/components/ui/button` or
`@repo/ui/components/data-table`. Bun bundles its TypeScript source with the
consuming app; there is no separate build or release.

Start a feature in its app. Move a pattern into `packages/ui/src/components`
when there is a concrete use and its props can describe what to display
without naming a route, permission, endpoint, or domain type. For example:

- `DataTable` renders columns and rows. The customer app defines the Project
  columns, decides which actions to offer, and supplies the links.
- `PageHeader` accepts the entity name and a `titleAction` slot. The app builds
  the settings link; it also supplies the ancestor links to `BreadcrumbTrail`.
- `ConfirmationDialog` handles focus and pending controls. The app's
  `ConfirmAction` checks session state, runs the mutation and maps errors.
  Role badges, account deletion review and notification items stay in the app.

For another app, declare `"@repo/ui": "workspace:*"` and import
`@repo/ui/styles.css` once from its Tailwind entry. Put `@source ".";` in
that entry if it lives in the app's `src` directory. The shared stylesheet
registers the UI sources; neither workspace needs to scan other apps.
Pass the app's storage key to `createThemePreference` from `@repo/ui/theme`.

From `apps/frontend`, use `bunx shadcn@latest add <component>` to add a
primitive. The two `components.json` files direct primitives to
`packages/ui/src/components/ui`, theme changes to the shared stylesheet,
and app blocks to `apps/frontend/src/presentation`. Preview the files and
dependencies with `--dry-run` before replacing a customized primitive.

## Frontend collections

Use `PageHeader` for the page title. Compose a `PageSection` and `SectionHeader`
for a collection within a page; use `SettingsSection` for a named settings group.
On organization and project detail pages, place the settings cog beside the name.
Keep the name form in **General** on the settings page and archive or restore in
the final lifecycle section, separate from **Save changes**.
For collections, keep the heading on the left and collection controls on the right.
Place the create action immediately before the labeled `CollectionFilter` and put
the results directly below. Keep actions for a single record in its row. Projects is the reference:
typing debounces the server query; clearing restores the list and retains focus.
Distinguish “no matches” from an empty collection.

For tabs that switch views of the same resource, put a labeled `TabsList` in
`PageHeader.actions` and the matching `TabsContent` below. The active underline
shares the header divider. Keep the table and its columns when a view is empty;
pass that view's message to `DataTable.empty`.

For filtered or paginated tables, define `DataColumn<Row>[]` in the feature and
render `DataTable` with the rows, a stable API row ID, an accessible table label,
and empty-state text. The renderer follows the [shadcn data table pattern](https://ui.shadcn.com/docs/components/radix/data-table)
using TanStack Table v9. Mark primary, numeric, and action cells with `meta.kind`.
For dense tables use `narrowLayout="stacked"` and `meta.mobileLabel` for secondary
fields. Keep row actions in the last column and permissions in the feature.

The app's `PagedQuery` maps query results and retry callbacks to the shared
`PagedCollection`. Query keys, access-error handling and cursors belong to
the app: never filter, sort or paginate just the loaded slice as if it were
the full collection. For a complete local dataset,
an accessor column can opt into sorting with `enableSorting: true`.
Use a semantic list with `collection-surface` and `collection-rows` for activity
feeds, and a plain shadcn `Table` for a static review. Neither needs a table engine.
