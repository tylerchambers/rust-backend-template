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
- **R4 — Infrastructure Pool, Lock, GUC, Crypto, Error Logging & Config Hardening**: `in_progress`
