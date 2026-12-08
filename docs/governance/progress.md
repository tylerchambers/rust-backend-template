# Architecture governance progress

Branch `governance/architecture`. Goal: converge the codebase toward single
source of truth, canonical implementations, deep modules, high cohesion/low
coupling, locality of change, deletion over accumulation, and enforceable
architecture — without changing external contracts or behavior.

Method per round: inventory evidence → caller analysis → lowest-complexity
option → behavioral baseline → migrate callers → delete replaced code →
verification (`cargo fmt`, `clippy -D warnings`, `cargo test -p domain -p
application`, infra tests against compose PostgreSQL, `bun test
apps/frontend/tests`, biome, contract drift check) → commit → record here.

## Baseline (2026-12-08, main @ 4ebe89e)

- `cargo check --locked --workspace --all-targets --all-features`: clean.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`: clean.
- `cargo test --locked -p domain -p application`: green.
- Architecture already enforced: `tests/workspace.test.mjs` (crate boundary
  rules via `cargo metadata`), `_contract` drift check for `openapi.json` and
  `sdk/src/schema.d.ts`, clippy pedantic + no-unwrap lints workspace-wide.

## Inventory summary

Four parallel scans (domain+application, infrastructure+api+bootstrap+apps,
frontend+sdk, tooling+config+docs). Overall entropy is low; the ADR-001/002
boundaries hold. Findings and dispositions live in
[task-pool.md](task-pool.md).

## Rounds

| Round | Contents | Verification | Status |
|-------|----------|--------------|--------|
| 0 | Governance tracking files | — | done (15a4a34) |
| 1 | Tooling: REDIS_URL passthrough, untrack `__pycache__`, Caddy pin note (T1, T2) | compose config review | done (6db67ca) |
| 2 | B4 canonical auth-admission route list | api tests incl. admission/429 (DB-backed) | done (65179a2) |
| 3 | B1 live-session predicate macro + B2 `require_member`/`require_admin`/`admin_status` split | clippy, unit tests, infra sessions/accounts/authority/identity tests, api tests (DB-backed) | done (779430f) |
| 4 | B3 last-admin helper, B7 uniform service re-exports | clippy, unit tests | done (8a1acb1) |
| 5 | B5 metrics via `errors::unavailable`, B6 tenant label | clippy, unit tests | done (749f958) |
| 6 | B8 SMTP parsing in `Config::load` | clippy, bootstrap tests | done (13bbe01) |
| 7 | F1 unified frontend error channel, F5 cursor reuse, F6 dead component | biome, tsc, 54 bun tests | done (9cfe9aa) |
| 8 | F2 application-owned project/org-creation mutations (+7 tests) | biome, tsc, 54 bun tests | done (6e5f2c0) |
| 9 | F3 `PagedQuery` skeleton ×7 pages, F4 Sessions on `ConfirmAction` | biome, tsc, 54 bun tests | done (5f1e7f1) |
| 10 | F7 mutation defaults on both query clients | biome, tsc, 54 bun tests | done (555829d) |

Cross-cutting checks after rounds 7-10: `tests/workspace.test.mjs` crate
boundary rules pass; OpenAPI/SDK contract drift check passes (artifacts
unchanged).

Round-3 note: B1 and B2's trait rename share `postgres/authority.rs`, so they
committed together; all other batches are independent commits.

Anti-regression review (round 1): no new executable rules added — the
existing enforcement (`tests/workspace.test.mjs` crate boundaries, contract
drift check, clippy pedantic, DB-backed behavior tests) already covers the
changed surfaces; macro/const single-sources are structurally
self-enforcing.

Known environmental gap: `infrastructure --test smtp_tls` requires
`TEST_TLS_DIR`/`TEST_SMTP_CERT` fixtures provided only by CI; fails
identically before and after these changes.
