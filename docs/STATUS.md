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
  overriding proposals, filing by `{identifier} - {label}.pdf`, a
  Rust CI job (fmt, clippy, test) on Ubuntu and Windows, and the ratatui
  interface (`agreemly tui`): convenio select/create, per-type document
  form, background scan, review/confirm-edit step and result screen,
  backed by the core `prepare_scan`/`confirm_scan` split. The Python
  application, tests and packaging were removed on this branch
  (`490c380`); `main` still holds the Python reference until the merge.
- Text-first extraction (issue #2, closed): recognition engines return
  text per page (`OcrEngine::recognize`) and `extract.rs` proposes
  normalized fields per document type (label search plus BRL/date/CNPJ/
  NFe-key parsers ported from the Python pipeline), with NFe access-key
  check digits validated alongside CNPJ at confirm time. Born-digital
  PDFs can be ingested without scanning via `scan add --pdf`
  (`prepare_pdf`: the file is copied into the workspace scan cache, the
  original is never modified, proposals come from the PDF text layer
  through `pdf-extract`, pages under 40 non-whitespace characters
  propose nothing). Scanned-page OCR is still pending.
- Physical validation on 2026-12-17 (Windows, Brother DCP-T820DW over
  eSCL): `doctor` mDNS discovery, CLI ADF simplex scan (2 pages) and
  flatbed scan (1 page) filed and cataloged, and the ratatui interface
  exercised in a real terminal (blank-page scan, review, confirm,
  terminal restore). ADF duplex was not exercised on hardware.

## Verification

| System | Commit | Checks run | Result |
| --- | --- | --- | --- |
| Windows (this machine) | `135ff96` (beta) | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` (exit 0), `cargo test --workspace` (40 passed: CLI 2, core 25, TUI 13), `bash scripts/check_privacy.sh` (exit 0); CLI smoke in a temp workspace: `scan add --pdf` on a synthetic one-page PDF filed the document as `aprovado` with normalized text-layer fields, and `doctor` mDNS discovery returned LAN scanners. GitHub CI run 49790785444 also passed the Rust-only jobs on `windows-latest` and `ubuntu-latest` at `135ff96` | Pass on 2026-12-16 (local + GitHub CI; interactive terminal use unverified) |
| Windows + physical scanner | `1a86c70` (beta) | Brother DCP-T820DW via eSCL in a temp workspace (fictitious convenio): `doctor` discovery; CLI `scan add --source adf` (200 DPI, 2 pages, filed `aprovado`); CLI `--source platen` (1 page, filed `aprovado`); TUI in Windows Terminal: convenio select, form, background ADF scan of a blank page, review, confirm (`aprovado`), quit with terminal restored. Filed PDFs and catalog rows verified on disk/SQLite (3 documents). No device address or serial recorded here | Pass on 2026-12-17 (physical scan + real terminal; duplex ADF and non-blank TUI scan unverified) |
| Linux | `135ff96` (beta) | GitHub CI run 49790785444: Rust-only job (privacy check, fmt, clippy `-D warnings`, test) on `ubuntu-latest` | Pass on 2026-12-16 (GitHub; not run locally) |
| Python (removed on beta) | `490c380` | Removed from `beta` (app, tests, packaging, lockfile). Last verified on `main` by GitHub CI run 46683722475 (2026-12-01); never run locally on this machine (`uv` missing, system Python 3.11) | **Removed from beta** |

## Work in progress / next steps

- Issue #1 (this rewrite): wire a real Rust OCR engine behind the
  `OcrEngine` trait for scanned pages (`oar-ocr` via `ort` approved as
  the direction; local model files, never downloaded at runtime), port
  block ingestion (page classification, segmentation, page-range
  splitting, document links), then run the pre-merge review battery
  and merge `beta` into `main`. Main-path physical scanning (ADF
  simplex/flatbed) and real-terminal TUI use were validated on
  2026-12-17; remaining manual checks are listed under gaps.
- Issue #2 (PDF text-layer extraction and intake) is closed:
  `2c727fa` + `135ff96`, verified above.
- Keep `main` and its CI jobs untouched while `beta` matures.

## Blockers and gaps

- Physical scanning is verified for ADF simplex and flatbed on one
  Brother model; ADF duplex is verified only through fake backends.
- Python removal is beta-only until the merge; `main` still ships the
  Python application and its CI.
- Scanned-page OCR still returns no text (`UnavailableOcr` in the scan
  flows, including the TUI); scan intake relies on operator-confirmed
  fields. Text-layer proposals exist only for PDF ingestion through
  the CLI (`scan add --pdf`); the TUI has no PDF intake yet.
- Multi-document block PDFs are not segmented: a PDF file ingests as
  one document of the operator-chosen type.
- Linux is verified for the Rust workspace only through CI, not on a local machine.
- The interactive TUI was exercised once in a real Windows terminal
  (blank-page ADF scan through review/confirm, clean exit/restore).
  Other terminal sizes, Ctrl+C during a scan, and non-blank TUI scans
  remain unverified manually.
