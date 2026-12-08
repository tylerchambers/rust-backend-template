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
| 0 | Governance tracking files | — | done |
