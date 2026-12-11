# Architectural Governance Progress

- **Worktree**: `.local/worktrees/arch-governance`
- **Branch**: `refactor/architecture-governance`
- **Base commit**: `5871c6f` (`Add the platform administration portal`)
- **Baseline verification**:
  - `just check-frontend`: PASS (Biome 144 files, tsc across `sdk`/`packages/ui`/`apps/frontend`/`apps/admin`, 79 Bun tests / 403 assertions).
  - `just check-backend`: PASS (OpenAPI/SDK drift check, `cargo fmt`, `cargo clippy --all-targets --all-features -D warnings`, `domain`/`application`/`bootstrap` unit + 15 compile-fail doctests, `tests/workspace.test.mjs`).

## Round Log

- **R1 — Enforceable Architecture & Fast-Feedback Quality Gates**: `done`
  - Added DB-free `api` unit and contract tests (`cargo test -p api --lib --test contract`) to `just check-backend`.
  - Enabled `clippy::allow_attributes_without_reason = "warn"` in root `Cargo.toml`.
  - Expanded `tests/workspace.test.mjs` with stricter Rust layer rules and JavaScript workspace isolation rules.
  - Added Biome `noRestrictedImports` overrides isolating `apps/frontend` from `apps/admin` and protecting `apps/frontend/src/{domain,infrastructure}`.
  - Pinned all 69 OpenAPI operations in `crates/api/tests/contract.rs`, asserted `additionalProperties: false` across all request body schemas, and verified every `AUTH_ADMISSION_ROUTES` entry is documented.
  - Recorded architecture map, task pool, and pending confirmations (`P1`–`P6`) under `docs/governance/`.
- **R2 — Domain Value Types, Export Hygiene & `PlatformAdministration` Boundary**: `done`
  - Added `domain::OperatorId`, `domain::LoginCode`, and `domain::AuditReason` with unit tests; re-exported `InvitationOutcome` at `domain` root and `OperatorAuthentication` / `PlatformAdministration` at `application` root.
  - Deleted duplicate 6-digit code validation across customer and operator auth, removed `application::platform::audit_reason`, removed redundant `application::administration::InvitationStatus` re-export, and dropped unused `serde` dependency from `crates/application/Cargo.toml`.
  - Closed `PlatformAdministration::reads()` bypass with explicit service methods, replaced kitchen-sink `PlatformFilter` with validated `PlatformPage`, `TenantResourceFilter`, and `AuditLogFilter` (moving filter validation out of `crates/api/src/platform.rs`), and migrated all platform projections, queries, and `PlatformCommand` variants to typed domain IDs.
  - Migrated `postgres/platform_reads.rs` from manual `PgRow::try_get` to `#[derive(sqlx::FromRow)]` (removing file-level `#![expect]`), extracted `apply_command` in `postgres/platform_lifecycle.rs`, and added `min_length = 1, max_length = 500` OpenAPI schema bounds to platform lifecycle reasons (`openapi.json` regenerated).
- **R3 — Application Port Cohesion**: `done`
  - Segregated `NotificationPublisher` and `NotifyingTenantTransaction` out of `TenantTransaction` so only notification-emitting workflows (`Projects`, `Invitations::accept`) require notification publishing; deleted dead `notify` stubs (including the `panic!` stub in `memberships` tests).
  - Removed redundant `user: UserId` parameter from all 5 `NotificationTransaction` methods, introduced dedicated `NotificationWork` in `postgres/notifications.rs`, switched to `begin_postgres`, and used `NotificationState::is_visible()` in `Notifications::{mark_read, dismiss}`.
  - Introduced typed `RateLimitKey` on `SecurityLimiter` (eliminating untyped string prefixes across `authentication`, `invitations`, and tests) and unified `IssuedSession::from_actor` across `confirm` and `rotate`.
- **R4 — Infrastructure Pool, Lock, GUC, Crypto, Error Logging & Config Hardening**: `done`
  - Eliminated dual-connection pool self-deadlock hazard in `postgres/invitations.rs` (`authorize_issuance`, `LockedIssue::publish`) by charging budgets inside the open transaction via `charge_budget` (committing only the debit on `RateLimited`).
  - Centralized cancellation-safe transaction startup (`Database::begin`), typed RLS GUC setters, and deterministic multi-tenant `lock_organizations` in `postgres/transaction.rs`; migrated remaining raw `pool.begin()` and `set_config` sites; moved invitation notice claim/dismiss SQL to `postgres/notifications.rs`.
  - Split `OperatorIdentity` out of `Database` so `Database` no longer carries divergent `Option<PgPool>` clones; explicitly closed `operator_issuer` pool on server shutdown (`apps/server/src/main.rs`).
  - Extracted `infrastructure::crypto` (`token_hash_bytes`, `token_hash`, `code_mac`), decoupling `redis.rs` from `postgres` and deduplicating HMAC code tagging.
  - Unified operator SQLSTATE error mapping (`errors::operator`), added sanitized adapter logging to River enqueue failures, `SmtpMailer::send_message`, and unconfigured operator issuer; collapsed double `river_job` scan in `postgres/metrics.rs` into one query; unified `bootstrap::optional_env` and `Config::environment()` across `bootstrap` and `apps/server`.
- **R5 — API Adapter Cohesion**: `done`
  - Moved `maxminddb` GeoIP lookup behind `application::authentication::SessionCountryLookup` implemented by `infrastructure::system::MaxMindCountryLookup`; removed `maxminddb` from `crates/api/Cargo.toml` and added `maxminddb` to forbidden `api` dependencies in `tests/workspace.test.mjs`.
  - Consolidated `operator_cookie`, `remove_operator_cookie`, `signed_out_response`, `operator_signed_out_response`, and `single_header` into `crates/api/src/cookies.rs`, eliminating the `operator_auth -> platform` reverse import and duplicated header/cookie builders.
  - Added typed Axum `FromRequestParts<State>` extractors (`SessionToken`, `OperatorToken`, `CorrelationId`, `AuthenticatedActor`) in `crates/api/src/extractors.rs` and migrated all customer and admin handlers off raw `HeaderMap` extraction.
  - Tightened `/v1/admin` origin matching in `middleware/security.rs`.
  - Verified all Rust backend rounds (`R1`–`R5`) against disposable Postgres 19 + Redis + Mailpit (`cargo test --locked -p infrastructure -p api`: 100% pass across all unit, contract, HTTP, RLS, locking, jobs, Redis, and adapter suites).
- **R6 — SDK Namespace Isolation & Shared Browser Protocol**: `done`
  - Split SDK types and client factories into `CustomerPaths`/`CustomerClient`/`createCustomerClient` and `AdminPaths`/`AdminClient`/`createAdminClient` (retaining `BackendClient`/`createBackendClient` for full-contract tests); migrated `apps/frontend` and `apps/admin` exclusively onto their own narrowed clients and enforced via Biome `noRestrictedImports`.
  - Consolidated `API_PAGE_SIZE`, `isValidCsrfToken`, `parseCsrfCookie` (64 lowercase hex + duplicate rejection), `nextPageCursor` (eliminating the unsafe `as keyof Row & string` cast), and ref-counted abort-aware `CsrfBootstrapper` into `sdk/src/index.ts`.
  - Migrated both `apps/frontend` and `apps/admin` onto the shared helpers (fixing missing hex validation in `apps/frontend` and missing concurrent bootstrap deduplication in `apps/admin`, with new regression tests); consolidated `requireStatus` and removed duplicate `AuthenticationError` re-export in `apps/frontend`.
- **R7 — Frontend Cache Boundaries, Shared `<Timestamp>`, `<SettingsSection>` & `@repo/ui` Hygiene**: `done`
  - Moved `applyOrganizationCreation`/`useOrganizationCreation` into `application/organizationLifecycle.ts`, added `useOrganizationChange` and `useRespondToInvitation`, moved `useProjectRename` into `application/projectRename.ts`, renamed `application/notifications.tsx` to `.ts`, and eliminated all `useQueryClient()` usage from `apps/frontend/src/presentation/**` (enforced via Biome `noRestrictedImports`).
  - Added shared `<Timestamp>` component in `@repo/ui/components/timestamp`, extended `SettingsSection` with `busy`/`className`, migrated `AccountSettings`, `AccountDeletion`, and `Sessions` to `<SettingsSection>` (`CONTRIBUTING.md:102`), migrated 5 ad-hoc `toLocaleString()` sites to `<Timestamp>`, added `inert={verifying}` in `SessionGate`, and removed dead `packages/ui/src/components/ui/avatar.tsx` and dead `"./hooks/*"` export.
- **R8 — `apps/admin` Boundary Decomposition, Query Key Authority, Typed Scope Guard & Unmount Teardown**: `done`
  - Extracted pure non-JSX resource metadata, lifecycle rules, cursor keys, and centralized query key builders (`operatorSessionKey`, `resourceListKey`, `resourceDetailKey`) into `apps/admin/src/resources.ts`, removing the inverted `resourcePages.ts -> catalog.tsx` import; enforced via Biome `noRestrictedImports` blocking `.tsx` UI imports from non-UI `apps/admin/src/*.ts` modules.
  - Replaced `any`-returning `Reflect.get` scope extraction in `apps/admin/src/api.ts` with type-safe `readStringField`.
  - Added unmount `cancelQueries()` + `clear()` teardown on `SignedIn`'s `QueryClient` and window `focus`/`visibilitychange` session rechecks in `apps/admin/src/Shell.tsx`; memoized `rows` in `CollectionView.tsx`; adopted `<Timestamp>` in `catalog.tsx`.
  - Updated `docs/adr-001.md` to document `OperatorMailQueue` and narrowed customer/admin SDK namespaces.
- **Independent Diff Review & Hardening**: `done`
  - Preserved durable `invite-org` budget debits when the supplemental Redis limiter rejects via `AuthorizedInvitationIssue::abort_preserving_budget` (with a Postgres integration test in `crates/infrastructure/tests/invitations.rs`).
  - Bound `Actor` directly inside `NotificationWork` so `NotificationTransaction::commit_change` no longer takes a redundant `&Actor` parameter; restored single-round-trip combined RLS `set_config` helpers in `postgres/invitations.rs`; adopted `Database::begin` across `accounts.rs`, `authentication.rs`, `sessions.rs`, and `platform_lifecycle.rs`.
  - Ordered `OperatorToken` before `Path(id)` on admin mutation handlers; tightened `contract.rs` so inline `requestBody` schemas cannot bypass the unknown-fields check; added `/v1/admin/auth/request` and `/v1/admin/auth/confirm` admission-bucket checks to `crates/api/tests/http.rs` and unit tests for `cookies.rs` and `extractors.rs`.
  - Fixed overlapping Biome `noRestrictedImports` overrides (repeating app-level SDK/cross-app restrictions in every layer override, widening `@repo/ui/**` globs and relative sibling paths, and protecting all `apps/admin/src/**/*.ts`) and verified negative probes directly against Biome.
  - Fixed the `CsrfBootstrapper` final-waiter abort race in `sdk/src/index.ts` (clearing `#inFlight` before aborting, with regression test), guarded exact `/v1/admin` in `AdminPaths`/`CustomerPaths`, prevented duplicate/cancelled `/v1/admin/me` refetches on focus/visibility return in `apps/admin/src/Shell.tsx`, expanded `tests/workspace.test.mjs` to inspect all JS dependency fields, and removed the dead `hooks` alias from `packages/ui/components.json`.

## Session 2 (2026-12-11)

- **Worktree / branch**: `.claude/worktrees/architecture-governance-2` / `worktree-architecture-governance-2`, based on `98c795d`.
- **Policy change**: the product has never been deployed to a persistent environment. Breaking changes to the API contract, SDK signatures, configuration and *existing* migrations are allowed, and compatibility shims are not wanted. This unblocks pending items that were deferred only to avoid forward migrations or contract changes (see the task pool).
- **Baseline**: `just check-frontend` PASS (81 Bun tests); `just check-backend` PASS.
- **DB-backed verification**: run on an isolated, disposable compose project (`rbt-governance`, ports 554x9/56389/51039/58049). The shared development database holds checksums from earlier, since-edited revisions of `202612100001`–`202612100003`, so `just check-db` against it fails at `migrate` until that database is recreated (`just down` + remove the volume).

### Round Log

- **R9 — Single authority for browser-write transport proof (Origin + CSRF + error envelope)**: `done`
  - Added `crates/api/src/transport.rs` (`Surface::of_route`, `is_protected_write`, `CSRF_HEADER`) as the only definition of which requests need same-origin proof and which origin; `middleware/security.rs` enforces it, and cookie names are constants in `cookies.rs`.
  - Added the `ContractTransport` OpenAPI modifier, which derives the required `Origin` and `x-csrf-token` header parameters for every protected write and a single default `ErrorBody` response for every operation. Deleted 31 + 31 + 2 hand-written header annotations and 54 per-handler default responses (which used six different descriptions). Contract parameter and response sets are unchanged (verified by a set diff); only ordering and descriptions are normalized.
  - SDK codegen removes client-supplied headers from call signatures (`header?: never`). The SDK client attaches `Origin` and the CSRF token to every protected write, and `cookieCsrfToken` owns the full browser double-submit protocol (read the cookie, deduplicate an abortable bootstrap, fail with `CsrfUnavailableError` before sending). `CsrfBootstrapper` and `isValidCsrfToken` became internal; client factories take an options object.
  - Deleted three parallel mechanisms from the apps: `writeHeaders`/`WriteHeaders`, every threaded `header` parameter (about 50 call sites across infrastructure, application and tests), `Authentication.prepareWrite` with its bootstrapper, `AdminApi.headers()` with its bootstrapper, the duplicate `x-csrf-token` middleware in `workspaceClient.ts`, and the `csrfCookie` re-export. Admin `finishChange` rethrows `CsrfUnavailableError` (never dispatched) instead of reporting an unknown write outcome.
  - Anti-regression: `contract.rs` asserts every write has exactly the enforced headers and every read has none; `tests/workspace.test.mjs` forbids restating transport parameters, default responses or cookie names in handlers; generated types reject explicit transport headers at compile time; `sdk/tests/csrf.test.ts` (added to `just check-frontend`) covers parsing, dedup, abort, restart, error kinds, write-only header attachment and fail-before-send.
  - Independent review found no enforcement regressions. It produced five fixes, all applied with tests:
    - A bootstrap network failure is now `CsrfUnavailableError("bootstrap", …, { cause })`, so admin reports a send failure instead of an unknown outcome.
    - The bootstrap URL joins a path-prefixed `baseUrl` the way openapi-fetch does.
    - Admin bootstrap failures keep status-specific copy.
    - Stale `writeHeaders` setup was removed from `projectLifecycle.test.ts`.
    - Codegen header stripping is limited to HTTP-method keys.
  - Verification: `just check-frontend` PASS (87 tests); `just check-backend` PASS; contract drift check PASS; DB-backed `cargo test -p infrastructure -p api` on the disposable stack PASS (31 suites, 98 tests).
- **P1 — closed as intentional (no change)**: an R10 attempt to pass SHA-256 digests into the operator and account-exit `SECURITY DEFINER` functions was reverted before commit. Those capabilities take the raw bearer on purpose (`202612090008_account_exit.sql`: they verify "the bearer, never a caller-supplied account ID or stored digest"). As a result, a leaked `token_hash` from a dump or backup is not a usable credential at the function boundary, and the runtime role cannot read `operator_sessions` at all. Customer sessions are verified by direct table queries, so hashing them in Rust is the right fit there. The two approaches protect different trust boundaries; this is not duplicated logic.
- **R11 — Cookie-only CSRF bootstrap endpoints (resolves P2)**: `done`
  - Sign-in emails link to `/sign-in#token`. The HTML `GET /v1/auth/confirmation` and `GET /v1/admin/auth/confirmation` pages no longer had a human audience; they existed only to set `__Host-csrf`. The admin variant also redirected to the customer `/sign-in`, which is a 404 on the admin host (P2).
  - Replaced both with `GET /v1/auth/csrf` and `GET /v1/admin/auth/csrf`: `204`, exactly one `__Host-csrf` cookie, no body, no session. Deleted `crates/api/src/pages/authentication.html`, its hash-pinned `CONFIRMATION_CSP`, and the HTML-page contract assertions. Responses now take the default script-free CSP.
  - Moved the SDK `CsrfBootstrapPath`, both apps, unit tests, SDK integration tests and system journeys (`edge.mjs`, `frontend.mjs`, `platform.integration.test.mjs`) to the new endpoints. `cookieCsrfToken` requires `204`.
  - Fixed a latent bug: if every waiter aborted before the shared bootstrap settled (an abort raised while the bootstrap fetch was starting), a later bootstrap failure became an unhandled promise rejection. The shared promise is now marked handled. The regression test fails without the fix.
  - Anti-regression: `middleware/tests.rs` pins status, a single cookie with its attributes, the empty body and the CSP for both surfaces; `contract.rs` pins the operation IDs and asserts the bootstraps document no body.
  - Verification: `just check-frontend` PASS (88 tests); `just check-backend` PASS; DB-backed suite on the disposable stack PASS (31 suites, 98 tests).
- **R12 — SDK owns request defaults and paging boundaries**: `done`
  - `createTypedClient` sets `cache: "no-store"` and `redirect: "error"` once (the API already answers `Cache-Control: no-store` and never redirects). Deleted 44 `redirect` and 17 `cache` per-call options from both apps.
  - Deleted the `workspacePage.ts` rename shim (`API_PAGE_SIZE as workspacePageSize`, `nextPageCursor as nextIdCursor`). Its six importers now use the SDK names directly.
  - Notification paging replaced a hand-rolled `rows.length === API_PAGE_SIZE` composite cursor with `nextPageCursor(rows, getter)`.
  - Anti-regression: `tests/workspace.test.mjs` forbids per-call `redirect`/`cache: "no-store"`, hand-written `x-csrf-token` and manual page-boundary checks in app sources (negative probe verified). The SDK unit test asserts every request is `no-store` and `redirect: "error"`.
  - Verification: `just check-frontend` PASS (88 tests); workspace rules PASS. No backend change.
- **R13 — One test-database fixture; adapter tests run under RLS**: `done`
  - Added `crates/infrastructure/tests/support` (`database()`, `admin_pool()`, `runtime_pool()`, `sign_in`/`sign_in_as`, `mailbox()`, `LOGIN_CODE_KEY`). Adapters always run on the runtime role (`DATABASE_URL`, subject to FORCE RLS as in production). The superuser pool is named `admin` and used only for migrations, seeding and cross-tenant assertions.
  - Fidelity fix: 9 test files (17 constructions) had built `Database` on the superuser pool, which bypasses RLS, so their adapter calls could not detect a policy bug. All now run as the runtime role, and the River worker tests run as the role the worker uses. Assertions that relied on the bypass now name `admin`, including the "illegal invitation transition is rejected even for the owner" checks, which would otherwise become silent zero-row no-ops.
  - Deleted 7 copies of the sign-in helper and 14 hand-rolled connect, migrate and construct setups. `Database.pool` is now `pub(crate)` (only tests reached into it).
  - Anti-regression: `tests/workspace.test.mjs` forbids direct `TEST_DATABASE_URL`/`DATABASE_URL` reads and ad-hoc `Database::new(.., &[17; 32])` in infrastructure tests outside `support`. `rls.rs` is exempt because it needs one connection that switches roles. A negative probe confirmed the rule fires.
  - Verification: `just check-backend` PASS; DB-backed suite PASS (31 suites, 98 tests).
- **R14 — API HTTP tests on the production roles**: `done`
  - `crates/api/tests/http.rs` replaced 10 hand-rolled superuser setups with one `database()` helper. The adapter now runs as `template_app`, and the operator issuer runs as `template_operator_issuer`, derived from the runtime URL the way `bootstrap::operator_issuer_pool` derives it. Before this, every HTTP journey, including operator sign-in, ran as the superuser and bypassed RLS and the issuer's grants.
  - The embedded `refresh_project_index` race test in `postgres/projects.rs` now runs on the runtime role, as the River worker does.
  - `just check-db` and `tests/system/integration.sh` export `OPERATOR_ISSUER_PASSWORD` (the smoke container still clears it explicitly).
  - Guard: the workspace rule now also requires every `Database::new` in `crates/api/tests` to take the runtime pool. A negative probe confirmed it.
  - Verification: `just check-backend` PASS; DB-backed suite PASS (31 suites, 98 tests).

### Session 2 convergence scan (after R14)
Rejected as not entropy (Deletion Test or different semantics):
- Per-module `storage()` error helpers in `postgres/*`: one line each, with a deliberate per-module telemetry label. The pattern is uniform.
- Tracing `Capture` writers in `storage_errors.rs` and `operator_mail_telemetry.rs`: two 10-line copies with different subscriber scopes (scoped vs global). A shared helper would be shallow and would couple log tests to the DB fixture.
- Port test doubles (`FixedClock`, `*Ids`, `TestCodes`): each encodes test-specific behaviour.
- `NotFound`/`SessionGate`/`SignIn` in both SPAs: app-specific copy and destinations, so this belongs to P6 (UX parity), not mechanical duplication.
- Configuration is already centralized in `bootstrap::config` (192 lines). Apps only add their own surface-specific keys.

No safe, high-value refactor remained without a product decision. The user then delegated P3–P5 and approved P6; see below.

### Session 2: delegated decisions (P3–P6)
- **Dev database**: recreated the `rust-backend-template` compose stack (`down -v`, including the Redis profile). `just check-db` now passes against it: 98/98. Run from a worktree with `COMPOSE_PROJECT_NAME=rust-backend-template`, or compose creates a second stack on the same ports.
- **P6 (`1dec480`)**:
  - `@repo/ui/lib/messages` owns standard request-failure copy. `knownStatusMessage` also defines which statuses are definite admin rejections and which are unknown outcomes.
  - Operation copy overrides only its own statuses, and its fallback never masks standard copy (new test).
  - Vocabulary: Sign in/out, admin (organization role), operator (platform), Invitations, Search, "Load more <noun>", "Could not …", no "Please", typographic punctuation.
  - The admin portal gained the shared dark-mode control it already stored a preference for.
  - Guard: the vocabulary rule and the single-source rule in `tests/workspace.test.mjs`, both checked with negative probes.
- **P5 (`7d2853d`)**: kept the optional issuer. Fixed `just dev`, which advertised a portal that could not sign in; verified a 202 from `/v1/admin/auth/request` on the dev stack (previously 503).
- **P4 (`953981e`)**: replaced the three-trait ladder with a single `authorize_admin` port method and one adapter lock sequence, shared with self-leave. `just check-backend` and the DB suite pass.
- **P3**: closed as intentional (see the task pool).

