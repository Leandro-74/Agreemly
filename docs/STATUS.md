# Status

Living state file. Rewrite at the end of each session; do not append logs.

## Current state

- Branch `beta` (from `9b55f9e`): Rust rewrite in progress, tracked by issue
  #1. The Python application on `main` is frozen and remains the reference
  build until the beta is validated and merged.
- Rust workspace (`crates/agreemly-core`, `crates/agreemly-cli`) links the
  StepBrother crates by Git tag `v0.1.1` for eSCL scanning; the StepBrother
  repository is not modified.
- Implemented on `beta`: document catalog (22 types) with the standard
  convenio subfolder layout, SQLite store, convenio creation with folder
  scaffold under `Documents/Convênios` by default, single-document scan
  intake (ADF simplex/duplex, flatbed, auto) with operator-confirmed fields
  overriding OCR proposals, filing by `{identifier} - {label}.pdf`, and a
  Rust CI job (fmt, clippy, test) on Ubuntu and Windows.

## Verification

| System | Commit | Checks run | Result |
| --- | --- | --- | --- |
| Windows (this machine) | `43468cf` (beta) | `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace` (15 passed), CLI smoke: `convenio add` created the 11 standard subfolders; `scan add` without a configured device exits 1 with guidance. GitHub CI run 49583921430 also passed the Rust and Python jobs on `windows-latest` at `6a5bb76` | Pass on 2026-12-15 |
| Linux | `6a5bb76` (beta) | GitHub CI run 49583921430: Rust job (fmt, clippy `-D warnings`, test) and Python job on `ubuntu-latest` | Pass on 2026-12-15 (GitHub; not run locally) |
| Windows/Linux (Python `main`) | `9b55f9e` | GitHub CI run 46683722475 (ruff, mypy, pytest, privacy check; Windows portable build) | Pass on 2026-12-01 (GitHub) |
| Python local (this machine) | — | Not run: `uv` is not installed and the system Python is 3.11 (project requires 3.12) | **Unverified locally** |

## Work in progress / next steps

- Issue #1 (this rewrite): wire a real Rust OCR engine behind the existing
  `OcrEngine` trait (ONNX PP-OCR candidate), add the ratatui intake screen
  with confirm/edit fields, port PDF text-layer block ingestion, and
  validate against a real eSCL scanner before merging `beta` into `main`.
- Keep `main` and its CI jobs untouched while `beta` matures.

## Blockers and gaps

- No physical scanner was exercised in the session that wrote this file;
  scanning is verified through fake backends and unit tests only.
- OCR extraction currently returns no proposals (`UnavailableOcr`); intake
  relies on operator-confirmed fields until the engine is wired.
- Linux is verified for the Rust workspace only through CI, not on a local machine.
