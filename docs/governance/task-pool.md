# Optimization task pool

Evidence-backed findings from the 2026-12-08 inventory. Dispositions:
**done** (shipped on `governance/architecture`), **accepted** (deliberate
deviation, rationale recorded), **pending-product** (needs an owner/product
decision; not touched).

## Done

| ID | Finding | Resolution | Commit |
|----|---------|-----------|--------|
| B1 | Live-session SQL predicate restated 8× across `postgres/sessions.rs`, `accounts.rs`, `authority.rs`. | `live_session_predicate!` macro owns the one idle-window clause; all 8 sites consume it. Variants without the user-disabled clause preserved. | 779430f |
| B2 | `TenantAuthority::is_admin` bool: load-bearing at 3 sites, silently discarded at 3 others. | Split: `require_member` / `require_admin` gates; `admin_status` remains only as response data. | 779430f |
| B3 | Last-admin guard duplicated in `memberships.rs` (`depart` vs `change_role`). | One `ensure_not_last_admin` helper. | 8a1acb1 |
| B4 | Auth-admission route list hard-coded in `middleware/security.rs`, drifting from `router.rs`. | `router::AUTH_ADMISSION_ROUTES` const consumed by the middleware; behavior pinned by DB-backed 429 tests. | 65179a2 |
| B5 | `postgres/metrics.rs` bypassed the canonical `errors::unavailable` translator. | Standard per-file `storage` shim, label `"metrics"`. | 749f958 |
| B6 | `postgres/transaction.rs` mislabeled all tenant errors `operation="projects"`. | Label `"tenant"`. | 749f958 |
| B7 | `application/src/lib.rs` re-exported only 3 of 6 services. | All six re-exported uniformly. | 8a1acb1 |
| B8 | SMTP env parsed inside `bootstrap/services.rs::mail()`. | `Config::load` parses `MailConfig`; `mail()` consumes it. Same error kinds/order. | 13bbe01 |
| T1 | `compose.api.yaml` `REDIS_URL:` null unset operator-supplied values. | `${REDIS_URL:-}` passthrough. | 6db67ca |
| T2 | `scripts/__pycache__/*.pyc` tracked; no Python ignores. | Untracked; `__pycache__/`/`*.pyc` ignored. | 6db67ca |
| F1 | Two frontend error channels with duplicated status→copy switches. | `WorkspaceHttpError` carries status + optional `StatusCopy` overrides; `workspaceError` is the sole resolver; 5 switches deleted. Two copy unifications (session 429, unknown-error fallback). | 9cfe9aa |
| F2 | Project/org-creation mutations bypassed `application/`; cache surgery inline in presentation. | `application/projectLifecycle.ts` owns all project mutations + org creation, mirroring `organizationLifecycle.ts`; 7 new tests. | 6e5f2c0 |
| F3 | Infinite-list skeleton copy-pasted in 7 pages (~30-45 lines each). | `presentation/shared/PagedQuery.tsx`; adopted in all 7. Net −213 lines in wave B. | 5f1e7f1 |
| F4 | `Sessions.tsx` reimplemented the confirm dialog instead of `ConfirmAction`. | Renders `ConfirmAction` (+ optional `fallbackFocusRef`); `useSessionManagement` shrunk to list + mutation. | 5f1e7f1 |
| F5 | `nextIdCursor` under-adopted (sessions/members inlined it). | Key-parameterized; reused. | 9cfe9aa |
| F6 | `components/ui/separator.tsx` orphaned. | Deleted. | 9cfe9aa |
| F7 | Mutation defaults restated ~9× across 7 files. | `defaultOptions.mutations` on both query clients; `gcTime: 0` stays inline where load-bearing. | 555829d |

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
