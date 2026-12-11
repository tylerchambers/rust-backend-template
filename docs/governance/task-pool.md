# Architectural Governance Task Pool

Each round executes a closed loop: baseline verification → full migration of callers → deletion of replaced code → independent review → verification → anti-regression check → commit.

## Active Batches

| Round | Batch | Priority | Status | Target Files / Scope |
| --- | --- | --- | --- | --- |
| **R1** | **Enforceable Architecture & Fast-Feedback Quality Gates** | P0 | `done` | `justfile`, `Cargo.toml`, `tests/workspace.test.mjs`, `biome.json`, `crates/api/tests/contract.rs`, `crates/api/src/middleware/tests.rs`, `docs/governance/*` |
| **R2** | **Domain Value Types, Export Hygiene & `PlatformAdministration` Boundary** | P0 | `done` | `crates/domain`, `crates/application/{Cargo.toml,src/{lib,administration,clock,authentication,operator_auth,platform}.rs}`, `crates/api/src/{platform,operator_auth,invitations,notifications,state}.rs`, `crates/infrastructure/src/postgres/{platform_reads,platform_lifecycle,operator_auth,administration,invitations}.rs`, `openapi.json`, `sdk/src/schema.d.ts` |
| **R3** | **Application Port Cohesion (`TenantTransaction`, `NotificationTransaction`, `SecurityLimiter`, `IssuedSession`)** | P1 | `done` | `crates/domain/src/notifications.rs`, `crates/application/src/{transaction,notifications,projects,invitations,authentication}.rs`, `crates/infrastructure/src/{postgres/{transaction,notifications,projects,invitations},redis}.rs`, `crates/application/tests/*` |
| **R4** | **Infrastructure Pool, Lock, GUC, Crypto, Error Logging & Config Hardening** | P0 | `done` | `crates/infrastructure/src/{crypto.rs,redis.rs,smtp.rs,postgres/*}`, `crates/bootstrap/src/{config,services}.rs`, `apps/server/src/{config,services,main}.rs`, `crates/infrastructure/tests/*` |
| **R5** | **API Adapter Cohesion (Cookies, Extractors, Single Header, GeoIP Port, Admin Admission Tests)** | P1 | `done` | `crates/api/src/{cookies,authentication,sessions,operator_auth,platform,middleware/*,session_details,state,pagination,openapi,router}.rs`, `crates/infrastructure/src/system.rs`, `apps/server/src/main.rs`, `crates/api/tests/http.rs`, `tests/workspace.test.mjs` |
| **R6** | **SDK Namespace Isolation & Shared Browser CSRF/Cursor/Error Protocol** | P0 | `done` | `sdk/src/*`, `apps/frontend/src/infrastructure/{browser,authentication,workspaceClient,workspaceResponse,workspacePage,sessions}.ts`, `apps/admin/src/{api,resourcePages,main}.ts`, frontend/admin tests |
| **R7** | **`apps/frontend` Cache Boundary Normalization, Shared `<Timestamp>`, `<SettingsSection>`, `@repo/ui` Hygiene** | P1 | `done` | `packages/ui/*`, `apps/frontend/src/{application/*,presentation/*}`, `biome.json`, frontend tests |
| **R8** | **`apps/admin` Boundary Decomposition, Query Key Authority, Typed Scope Guard & Unmount Teardown** | P1 | `done` | `apps/admin/src/*`, `apps/admin/tests/*`, `biome.json`, `docs/adr-001.md` |

| **R9** | **Single authority for browser-write transport proof (Origin + CSRF + error envelope)** | P0 | `done` | `crates/api/src/{transport,openapi,cookies,extractors,middleware/security,*handlers}.rs`, `crates/api/tests/contract.rs`, `sdk/{generate-entry.ts,src/index.ts,tests/*}`, `apps/{frontend,admin}/src/**`, app tests, `tests/workspace.test.mjs`, `justfile`, `docs/adr-001.md`, `CONTRIBUTING.md` |
| **R11** | **Cookie-only CSRF bootstrap endpoints (resolves P2)** | P1 | `done` | `crates/api/src/{authentication,operator_auth,router,openapi}.rs`, `crates/api/src/pages/*` (deleted), API tests, `sdk/src/index.ts`, app wiring and tests, `tests/system/{edge,frontend,platform.integration.test}.mjs`, `docs/adr-001.md` |
| **R12** | **SDK owns request defaults and paging boundaries** | P2 | `done` | `sdk/src/index.ts`, `apps/frontend/src/infrastructure/*` (`workspacePage.ts` deleted), `apps/admin/src/api.ts`, `sdk/tests/csrf.test.ts`, `tests/workspace.test.mjs` |
| **R13** | **One test-database fixture; adapter tests run under RLS** | P1 | `done` | `crates/infrastructure/tests/{support/mod.rs,*.rs}`, `crates/infrastructure/src/postgres/database.rs`, `crates/api/tests/http.rs`, `tests/workspace.test.mjs` |
| **R14** | **API HTTP tests on the runtime and issuer roles** | P2 | `done` | `crates/api/tests/http.rs`, `crates/infrastructure/src/postgres/projects.rs`, `justfile`, `tests/system/integration.sh`, `tests/workspace.test.mjs` |

## Pending Confirmation (Requires Product Decision, Schema Migration, or Breaking Tradeoff)

| ID | Topic | Rationale & Decision Needed |
| --- | --- | --- |
| **P1** | **Raw bearer tokens passed to PostgreSQL `SECURITY DEFINER` SQL functions** | **Closed (2026-12-11): intentional.** The functions verify the raw bearer so that a stored digest is never a credential; the runtime cannot read `operator_sessions`. See progress log, Session 2. |
| **P2** | **`GET /v1/admin/auth/confirmation` HTML redirect target** | **Resolved by R11 (2026-12-11).** Both confirmation pages were replaced by cookie-only `GET …/auth/csrf` endpoints. |
| **P3** | **Decomposing 18-method `IdentityRepository` (`Authentication` vs `Accounts` vs `SourceRateLimiter`)** | High test blast radius (~15 infrastructure integration tests import `IdentityRepository`), and ADR-001 already documents that transaction-atomic session/credential rules live in the identity adapter by design. Confirm whether splitting `SourceRateLimiter` and `Accounts` into separate services/ports is desired. |
| **P4** | **Simplifying 3-hop `authority.rs` lock-ladder typestate (`PrecheckedAuthority` → `OrganizationLockedAuthority` → `UsersLockedAdminAuthority`)** | Currently verified by 14 `compile_fail` doctests in `crates/application`. Collapsing into single adapter methods (`authorize_admin`, matching `authorize_issuance`/`authorize_leave`/`authorize_change`) while keeping `StagedTenantWork` internal to `infrastructure` would delete ~250 LOC, trading application-layer compile-time lock-order enforcement for adapter-layer enforcement. |
| **P5** | **Server startup behavior when `ADMIN_ORIGIN` is configured without `OPERATOR_ISSUER_PASSWORD`** | Currently boots with operator sign-in disabled (returning 503). Confirm whether production mode should fail fast on startup or keep explicit disabled mode (R4 adds sanitized error logging either way). |
| **P6** | **Cross-app copy & feature parity (`"Admin"` vs `"Administrator"` role label; Dark mode toggle in Administration portal)** | Product/UX decisions; preserve existing labels and UI surfaces until confirmed. |
