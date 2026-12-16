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
  backed by the core `prepare_scan`/`confirm_scan` split.

## Verification

| System | Commit | Checks run | Result |
| --- | --- | --- | --- |
| Windows (this machine) | `0812fba` (beta) | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` (exit 0), `cargo test --workspace` (30 passed: CLI 2, core 15, TUI 13), `agreemly --help` and `agreemly tui --help` probes. CI for these commits was pending when this row was written | Pass on 2026-12-16 (local checks; interactive terminal use unverified) |
| Linux | `ed296c2` (beta) | GitHub CI run 49583921430: Rust job (fmt, clippy `-D warnings`, test) and Python job on `ubuntu-latest`. The TUI commits (`cbcde75`..`0812fba`) had no Linux CI result yet when this row was written | Pass for `ed296c2` on 2026-12-15 (GitHub); **pending for the TUI commits** |
| Windows/Linux (Python `main`) | `9b55f9e` | GitHub CI run 46683722475 (ruff, mypy, pytest, privacy check; Windows portable build) | Pass on 2026-12-01 (GitHub) |
| Python local (this machine) | — | Not run: `uv` is not installed and the system Python is 3.11 (project requires 3.12) | **Unverified locally** |

## Work in progress / next steps

- Issue #1 (this rewrite): wire a real Rust OCR engine behind the existing
  `OcrEngine` trait (ONNX PP-OCR candidate), port PDF text-layer block
  ingestion, exercise the interactive TUI in a real terminal, and validate
  against a real eSCL scanner before merging `beta` into `main`.
- Keep `main` and its CI jobs untouched while `beta` matures.

## Blockers and gaps

- No physical scanner was exercised in the session that wrote this file;
  scanning is verified through fake backends and unit tests only.
- OCR extraction currently returns no proposals (`UnavailableOcr`); intake
  relies on operator-confirmed fields until the engine is wired.
- Linux is verified for the Rust workspace only through CI, not on a local machine.
- The interactive TUI was verified through state-model/unit tests and
  `TestBackend` rendering only; it was not run in a real terminal, so
  layout on a physical terminal, Ctrl+C during a scan and terminal
  restore on exit remain unverified manually.
