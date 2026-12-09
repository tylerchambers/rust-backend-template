# Architecture Map & Entropy Baseline

Generated from full-codebase audit of `main` (`5871c6f`). Companion to [`docs/adr-001.md`](../adr-001.md).

## 1. System Topology & Dependency Graph

### Rust Workspace (`Cargo.toml`)
```text
apps/server ──▶ bootstrap ──▶ infrastructure ──▶ application ──▶ domain
     │               │                                ▲              ▲
     └───────────────┼──▶ api ────────────────────────┴──────────────┘
                     │
apps/worker ─────────┴──▶ infrastructure
apps/migrate (standalone migration binary; SQLx + River migrations)
```

- **`crates/domain`**: Pure domain error (`Error`), typed IDs (`UserId`, `SessionId`, `OrganizationId`, `ProjectId`, `InvitationId`, `NotificationId`; adding `OperatorId`), value parsers (`EmailAddress`, `validate_name`; adding `LoginCode`, `AuditReason`), `Project` entity, `InvitationStatus`, `Notification*`.
- **`crates/application`**: Use-case services and consumer-owned ports (`Authentication`, `Organizations`, `Memberships`, `Invitations`, `Projects`, `Administration`, `Notifications`, `OperatorAuthentication`, `PlatformAdministration`, plus `Actor`, `Clock`, `IdGenerator`, `Secrets`, `TenantTransaction`, `authority`).
- **`crates/infrastructure`**: PostgreSQL adapters (`Database`, `TenantWork`, `StagedTenantWork`, `DiscoveryWork`), River client & workers (`ProjectChanged`, `InvitationEmail`, `Cleanup`), Redis (`ProjectCache`, `SecurityLimiter`), SMTP (`SmtpMailer`, `OperatorMailQueue`), system adapters (`SystemClock`, `SystemIds`, `SystemSecrets`).
- **`crates/api`**: Axum router (69 OpenAPI operations: 42 `/v1/*` customer, 27 `/v1/admin/*` operator), security/transport middleware, cookies, OpenAPI contract (`utoipa`), HTTP metrics (`prometheus-client`), session details (User-Agent + GeoIP).
- **`crates/bootstrap`**: Runtime config (`DATABASE_URL`, `LOGIN_CODE_KEY`, `PUBLIC_ORIGIN`, `MAIL_MODE`, `SMTP_*`, `ENVIRONMENT`), PostgreSQL pool & role verification, SMTP wiring, tracing & shutdown.
- **`apps/server`**: Composes `api` + `bootstrap` + `infrastructure` + operational routes (`/ready`, `/metrics`).
- **`apps/worker`**: Composes River worker (`"default"` queue, periodic identity cleanup) without HTTP.
- **`apps/migrate`**: Applies River + SQLx migrations (deliberately decoupled from `bootstrap` per ADR-001).

### TypeScript / Browser Workspace (`package.json`)
```text
apps/frontend ──▶ @repo/ui (packages/ui)
     │        └──▶ rust-backend-template-sdk (sdk)
     │
apps/admin    ──▶ @repo/ui (packages/ui)
              └──▶ rust-backend-template-sdk (sdk)
```

- **`sdk`**: Generated `openapi-typescript` declarations (`sdk/src/schema.d.ts`) + handwritten `openapi-fetch` client wrapper (`sdk/src/index.ts`).
- **`packages/ui` (`@repo/ui`)**: Pure React + Radix + Tailwind + TanStack Table v9 presentation library, design tokens, and theme preference helper.
- **`apps/frontend`**: Customer "Project desk" React SPA (`domain/`, `infrastructure/`, `application/`, `bootstrap/`, `presentation/`).
- **`apps/admin`**: Platform "Administration" React SPA (separate hostname, cookies, bundle; flat `src/` layout).

## 2. State Ownership Map

| State / Resource | Authoritative Owner | Notes / Risks Identified |
| --- | --- | --- |
| Runtime PostgreSQL pool | `apps/server/src/main.rs`, `apps/worker/src/main.rs` | Closed cleanly on shutdown. |
| Operator issuer PostgreSQL pool | `apps/server/src/services.rs` (cloned onto `Database`) | **Gap**: never closed on shutdown; `Database` cloned with divergent `operator_issuer` state. |
| Transaction-local RLS GUCs | `crates/infrastructure/src/postgres/*` | **Gap**: `app.organization_id`, `app.discovery_user_id`, `app.invitation_recipient`, `app.notification_user_id` set inline across 7 files; 3 sites bypass `begin_postgres`. |
| PostgreSQL lock ladder | `postgres/authority.rs`, `accounts.rs`, `platform_lifecycle.rs`, `invitations.rs` | **Gap**: `invitations.rs` opens a second pool connection for `admit_budget` while holding an open locked transaction (self-deadlock risk under load). |
| Redis cache & supplemental limiter | `infrastructure::redis::RedisAdapters` | 30s project-page cache (fail-open), 900s limiter (fail-closed). |
| Mail transport & operator mail queue | `infrastructure::smtp::SmtpMailer` + `OperatorMailQueue` | Customer SMTP errors dropped without adapter log; `OperatorMailQueue` uses bounded mpsc(8). |
| Browser identity `QueryClient` | `apps/frontend/src/main.tsx`, `apps/admin/src/main.tsx` | Kept outside actor-scoped cache so account switches discard tenant data. |
| Actor-scoped `QueryClient` | `apps/frontend/src/application/accountSession.tsx`, `apps/admin/src/Shell.tsx` | **Gap**: `apps/admin` does not call `cancelQueries()` + `clear()` on unmount. |
| Browser CSRF token & bootstrap | `apps/frontend/src/infrastructure/{browser,authentication,workspaceClient}.ts`, `apps/admin/src/api.ts` | **Gap**: duplicated with drift (`frontend` omits 64-hex check; `admin` omits concurrent dedup and `AbortSignal`). |

## 3. Technical Solutions Inventory

| Concern | Canonical Solution | Deviations / Parallel Solutions Found |
| --- | --- | --- |
| HTTP framework & OpenAPI | Axum 0.8 + Utoipa 6 | `maxminddb` GeoIP reader directly inside `crates/api` instead of behind a port. |
| Persistence & Jobs | SQLx 0.9 + River 0.6 | 3 `sqlx::query!` vs ~95 dynamic queries; manual `PgRow::try_get` in `platform_reads.rs`; `projects.rs` embeds live-DB tests in `src/`. |
| Hashing & HMAC | `sha2` + `ring::hmac` | Duplicated code MAC in `authentication.rs` & `operator_auth.rs`; `redis.rs` imports `postgres::token_hash`. |
| Frontend state & queries | TanStack Query v5 + TanStack Router | `apps/frontend` presentation directly imports `useQueryClient` in 3 files; `apps/admin` mixes query keys across 3 files and inverts `resourcePages.ts -> catalog.tsx`. |
| UI components & styling | `@repo/ui` (Radix + Tailwind + TanStack Table v9) | Dead `avatar.tsx` & `"./hooks/*"` export; ad-hoc `toLocaleString()` in 5 frontend sites; 3 settings sections bypass `<SettingsSection>`. |
| Linting & architecture gates | `cargo clippy`, `biome`, `tests/workspace.test.mjs`, `crates/api/tests/contract.rs` | `just check backend` skips DB-free `api` unit/contract tests; `contract.rs` omits 26/27 admin ops; `biome.json` has no `apps/frontend` / `apps/admin` import boundaries. |

## 4. Duplicate Implementations & Standards Deviations Summary

1. **Duplicate 6-digit login code validation** (`application/src/authentication.rs` vs `operator_auth.rs`) and `audit_reason` living in `application/src/platform.rs` instead of `domain`.
2. **Untyped `Uuid`s & `PlatformAdministration::reads()` bypass**: `PlatformAdministration` exposes raw `&dyn PlatformRead`, pushing `search_term` & `from >= until` validation into `crates/api/src/platform.rs`, and flattens 3 query shapes into an 8-field `PlatformFilter`.
3. **Interface segregation / redundant params**: `TenantTransaction::notify` forced onto non-notifying capabilities (`memberships.rs` test panics); `NotificationTransaction` re-takes `user: UserId` despite `begin_notifications(actor)` binding `user_id`.
4. **Infrastructure duplication & correctness**: dual-connection `admit_budget` in `postgres/invitations.rs`; 3 raw `pool.begin()` calls; scattered RLS `set_config`; duplicated `OP401` error mapping; silent River/SMTP/missing-issuer `Error::Unavailable`; duplicated `optional_env` + inconsistent `ENVIRONMENT` parsing between `bootstrap` and `server`; double `river_job` scan in `postgres/metrics.rs`; `OperatorIdentity` tangled into `Database`.
5. **API duplication**: `__Host-operator` cookie constructors in `operator_auth.rs` + `operator_token` in `platform.rs` instead of `cookies.rs`; 11 repeated `__Host-session` extractions; duplicated `signed_out()` & `single_header()`; missing `#[schema(min_length = 1, max_length = 500)]` on platform lifecycle reasons.
6. **Frontend/Admin/UI duplication & drift**: divergent CSRF parsing/bootstrap; unsafe `as keyof Row & string` in `workspacePage.ts` and `Reflect.get` (`any`) in `apps/admin/src/api.ts`; `useOrganizationCreation` inside `projectLifecycle.ts`; `useProjectRename` inside `presentation/`; `resourcePages.ts -> catalog.tsx` inversion; uncleaned `QueryClient` on unmount in `apps/admin/src/Shell.tsx`; duplicated `PagedQuery` & 250ms debounce; ad-hoc timestamps and raw `PageSection` settings blocks.
