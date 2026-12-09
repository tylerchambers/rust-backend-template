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
- **R8 — `apps/admin` Boundary Decomposition, Query Key Authority, Typed Scope Guard & Unmount Teardown**: `in_progress`
