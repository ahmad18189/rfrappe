---
name: requirement
description: Implement or verify one SRS requirement (IDs like CLI-03, DOC-02, TXN-01). Use when asked to work on, test or report the status of a requirement or a gate.
---

# Working a requirement

1. Find the row in `requirements/register.csv` and read its text in `docs/SRS.txt` (the `srs_page`
   column gives the page): both the required behaviour and the verification column.
2. Establish the reference contract with the `upstream-ref` skill or the `frappe-expert` agent.
3. If the work touches the Python/Rust boundary, run the `debate` skill first.
4. Implement with `rust-developer`. Name tests after the requirement they exercise.
5. Have `compat-qa` check the test against the SRS pass condition.
6. Run `cargo fmt --all --check && cargo clippy --workspace --all-targets && cargo test --workspace`.
7. Update the `status` column: `unverified` (default), `implemented` (code and local tests exist,
   no reference comparison), `passed` (reference diff and input manifest recorded, SRS QA-04).
   Say which pair (A/B/C/D) the result applies to.
