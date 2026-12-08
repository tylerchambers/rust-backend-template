# Optimization task pool

Evidence-backed findings from the 2026-12-08 inventory. Dispositions:
**queued** (will fix), **accepted** (deliberate deviation, rationale recorded),
**pending-product** (needs an owner/product decision; not touched).

## Queued

| ID | Finding | Value/Risk | Plan |
|----|---------|-----------|------|
| B1 | Live-session SQL predicate (`last_seen_at` idle window, `revoked_at IS NULL`, `expires_at`, `NOT disabled`) restated 8× across `postgres/sessions.rs` (5), `accounts.rs` (1), `authority.rs` (2). Only one variant covered by `authenticated_session_sql!`. | med/low | Canonical `live_session` predicate macro in `sessions.rs`, mirroring `pending_invitation_predicate!`; substitute all 8 sites. |
| B2 | `TenantAuthority::is_admin` bool is load-bearing at 3 call sites and silently discarded at 3 others — two authorization semantics behind one method. | med/low | Split into `require_member` / `require_admin`; keep a status read only where the bool is data (`organizations::get`). |
| B3 | Last-admin guard duplicated with divergent shapes in `application/memberships.rs` (`depart` vs `change_role`). | low-med/low | One private helper. |
| B4 | Route table in 3 places: `api/router.rs`, hard-coded path list in `middleware/security.rs`, `openapi.rs`. Forgotten middleware update silently degrades admission to write-budget. | med/low-med | Single canonical const list of authentication-admission paths; middleware matches it; contract test pins. |
| B5 | `postgres/metrics.rs` maps sqlx errors with `|_| Error::Unavailable`, bypassing the canonical `errors::unavailable` translator (unclassified, unlogged). | low-med/low | Route through `errors::unavailable(error, "metrics")`. |
| B6 | `postgres/transaction.rs` labels all tenant-transaction storage errors `operation="projects"` though it serves all entity modules. | low/none | Label `"tenant"`. |
| B7 | `application/src/lib.rs` re-exports only 3 of 6 services. | low/low | Consistent surface. |
| B8 | SMTP env vars parsed inside `bootstrap/services.rs::mail()` constructor instead of `config.rs` with the rest. | low/low | Parse in `Config::load`, pass to `mail()`. |
| T1 | `compose.api.yaml` sets `REDIS_URL:` (null) which unsets it even when an operator supplies it via env file — contradicts `.env.example`. | med/low | `REDIS_URL: ${REDIS_URL:-}` passthrough. |
| T2 | `scripts/__pycache__/*.pyc` tracked in git; `.gitignore` has no Python entries. | med/low | Untrack + ignore `__pycache__/`. |
| F1 | Frontend: two error channels (`WorkspaceHttpError`+`workspaceError` vs `AuthenticationError` + 5 bespoke status switches) with duplicated status→copy mapping. | high/med | One error type carrying status; one mapper owns all status→copy; per-call overrides only where copy is genuinely specific. |
| F2 | Frontend: project mutations + create-organization bypass `application/` and do cache surgery inline in presentation; team/org-lifecycle go through `application/`. | high/low | `application/projectLifecycle.ts` + create-org move, mirroring `organizationLifecycle.ts`. |
| F3 | Frontend: infinite-list page skeleton copy-pasted in 7 presentation files (~30-45 lines each, character-identical retry branching). | med/low | One `PagedQuery` wrapper; adopt in all 7. |
| F4 | Frontend: `Sessions.tsx` reimplements confirm-dialog focus capture/restore instead of canonical `ConfirmAction` (used by 8 sites). | med/med | Render `ConfirmAction`; shrink `useSessionManagement`. |
| F5 | Frontend: `nextIdCursor` helper under-adopted; `sessions.ts`/`members.ts` inline the same expression. | low/low | Parameterize key, reuse. |
| F6 | Frontend: `components/ui/separator.tsx` orphaned (zero imports). | low/low | Delete. |
| F7 | Frontend: mutation defaults (`retry: false, networkMode: "always", gcTime: 0`) restated ~8×. | low/low | Centralize in QueryClient `mutationDefaults`. |

## Accepted deviations (rationale recorded, do not churn)

- **Production compose duplication** (env contract ×2, hardening block ×3,
  Caddy service ×2): per-unit compose projects are an intentional
  secrets-isolation boundary documented in `docs/operations.md`. Anchors
  cannot cross files. The Caddy digest double-pin is the only real drift
  surface; noted in `compose.yaml`.
- **Dual rate-limit mechanisms** (PostgreSQL durable budgets + Redis
  fail-closed supplemental limiter): intentional defense-in-depth, documented
  in `application/authentication.rs`. Window/limit constants remain
  per-store policy.
- **Redis namespace charset validation** in both `apps/server/config.rs` and
  `infrastructure/redis.rs`: boundary defense-in-depth; `RedisAdapters` is
  `pub`, so the inner check earns its keep.
- **Frontend zod response schemas** mirroring the OpenAPI contract: deliberate
  runtime validation at the boundary; `sdk/tests/contracts.integration.test.ts`
  guards drift. Generated types are compile-time only and are not imported —
  do not "unify" by deleting runtime validation.
- **`apps/migrate` standalone failure taxonomy**: adopting
  `bootstrap::Failure` would pull the whole `infrastructure` crate (redis,
  lettre, sqlx pool machinery) into the migration binary. The diagnostic
  codes are a stable operator contract; drift risk is lower than the
  coupling cost.
- **Dev credentials/ports repeated** across justfile/compose/tests/README:
  throwaway local-only values; centralizing adds indirection without payoff.
- **`InvitationStatus::resolve`** mirrors persisted flag columns in domain:
  documented and test-covered mapping of the storage representation.
- **CI tool version pins** in two workflow files: no native sharing mechanism;
  upgrade cadence is low.

## Pending product/owner decisions

- **P1 — Two member-listing read models.** `Organizations::members`
  (`MemberSummary{id,is_admin}`, member-gated) vs
  `Administration::member_directory` (`DirectoryMember{id,email,is_admin}`,
  admin-gated). Same rows, different gate and email column. Merge only if
  non-admin member listing is not a real requirement — it is API-visible, so
  this needs an explicit product answer.
- **P2 — Projects write path lacks the phased lock-ladder** that memberships
  and invitations use. Assessment: project rows are single-tenant resources
  serialized by optimistic versioning; no cross-identity locking exists to
  enforce. Proposed resolution: document the deviation in `projects.rs`
  rather than buy typestate scaffolding with nothing to prove. Confirm.
- **P3 — `Authentication` is a sanctioned facade**: the adapter owns
  database-time validity, budgets and token hashing by design (ADR-001
  consistency contracts). Any *new* auth rule must not copy this delegation
  without equivalent justification. Governance note only; confirm.
