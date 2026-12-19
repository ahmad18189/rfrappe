# RFrappe: the Frappe framework rebuilt in Rust

Status: `docs/status.md`. Pinned upstream commits: `baseline.json`. The Bench CLI that drives
RFrappe is rbench (github.com/ahmad18189/rbench), a separate repo.

## Commands

- In Docker: `docker compose up -d`, then prefix commands with `docker compose exec dev`
- `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt --all --check`
  (and `-p frappe-core --features db` for the database tools)
- `docker compose exec dev tools/proto-test` builds `frappe._core` and runs the Python probes
- `tools/upstream <repo> <path>` prints a pinned upstream file
- The stock reference bench the comparisons read is installed by rbench's `tools/baseline-install`

## Rules

- ERPNext, CRM and HRMS are never modified, patched or special-cased.
- Reference behaviour comes from the pinned source, cited as `repo:path:line`, not from memory.
- Nothing is "compatible" or "passed" without a comparison against the reference.
- Unknown or unimplemented behaviour fails visibly; it is never passed on silently.
- `crates/bench-protocol` is a copy of rbench's crate of the same name: change both together.

## Personas and skills

- Agents: `frappe-expert` (reference behaviour, read-only), `rust-developer` (Rust side),
  `compat-qa` (verification).
- Decisions on the Python/Rust boundary go through the `debate` skill and are recorded in
  `docs/decisions/`. Use `requirement` to work a requirement ID and `upstream-ref` to read the
  reference.
