# Status

Living state file. Rewrite at the end of each session; do not append logs.

## Current state

- Branch `beta` (from `9b55f9e`): Rust rewrite in progress, tracked by issue
  #1. The Python application on `main` is frozen and remains the reference
  build until the beta is validated and merged.
- Rust workspace (`crates/agreemly-core`, `crates/agreemly-cli`,
  `crates/agreemly-tui`) links the
  StepBrother crates by Git tag `v0.1.1` for eSCL scanning; the StepBrother
  repository is not modified.
- Implemented on `beta`: document catalog (22 types) with the standard
  convenio subfolder layout, SQLite store, convenio creation with folder
  scaffold under `Documents/Convênios` by default, single-document scan
  intake (ADF simplex/duplex, flatbed, auto) with operator-confirmed fields
  overriding OCR proposals, filing by `{identifier} - {label}.pdf`, a
  Rust CI job (fmt, clippy, test) on Ubuntu and Windows, and the ratatui
  interface (`agreemly tui`): convenio select/create, per-type document
  form, background scan, review/confirm-edit step and result screen,
  backed by the core `prepare_scan`/`confirm_scan` split. The Python
  application, tests and packaging were removed on this branch
  (`490c380`); `main` still holds the Python reference until the merge.

## Verification

| System | Commit | Checks run | Result |
| --- | --- | --- | --- |
| Windows (this machine) | `12ef6d5` (beta) | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` (exit 0), `cargo test --workspace` (30 passed: CLI 2, core 15, TUI 13), `bash scripts/check_privacy.sh` (exit 0; shell port of the Python check). GitHub CI run 49787247439 also passed the Rust-only jobs on `windows-latest` at `12ef6d5` | Pass on 2026-12-16 (local + GitHub CI; interactive terminal use unverified) |
| Linux | `12ef6d5` (beta) | GitHub CI run 49787247439: Rust-only job (privacy check, fmt, clippy `-D warnings`, test) on `ubuntu-latest` — includes the Python-removal commits | Pass on 2026-12-16 (GitHub; not run locally) |
| Python (removed on beta) | `490c380` | Removed from `beta` (app, tests, packaging, lockfile). Last verified on `main` by GitHub CI run 46683722475 (2026-12-01); never run locally on this machine (`uv` missing, system Python 3.11) | **Removed from beta** |

## Work in progress / next steps

- Issue #1 (this rewrite): wire a real Rust OCR engine behind the existing
  `OcrEngine` trait (ONNX PP-OCR candidate), port PDF text-layer block
  ingestion, exercise the interactive TUI in a real terminal, and validate
  against a real eSCL scanner before merging `beta` into `main`.
- Keep `main` and its CI jobs untouched while `beta` matures.

## Blockers and gaps

- No physical scanner was exercised in the session that wrote this file;
  scanning is verified through fake backends and unit tests only.
- Python removal is beta-only until the merge; `main` still ships the
  Python application and its CI.
- OCR extraction currently returns no proposals (`UnavailableOcr`); intake
  relies on operator-confirmed fields until the engine is wired.
- Linux is verified for the Rust workspace only through CI, not on a local machine.
- The interactive TUI was verified through state-model/unit tests and
  `TestBackend` rendering only; it was not run in a real terminal, so
  layout on a physical terminal, Ctrl+C during a scan and terminal
  restore on exit remain unverified manually.
