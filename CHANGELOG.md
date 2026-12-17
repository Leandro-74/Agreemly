# Changelog

All notable changes to this project are documented here, following
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Rust rewrite started on the `beta` branch (issue #1): core catalog, SQLite
  store and convenio folder filing; scanning intake linked to the
  StepBrother eSCL crates (ADF and flatbed); `doctor`, `types`,
  `convenio add/list` and `scan add` CLI commands; Rust CI checks
  (fmt, clippy, test) on Linux and Windows. The Python application on
  `main` is unchanged until the beta is validated.
- Ratatui terminal interface (`agreemly tui`, also shipped as the
  `agreemly-tui` binary): convenio selection/creation, per-type document
  form, background scanning via the StepBrother crates, a review step
  where the operator confirms or edits proposed fields before filing,
  and a result screen with `aprovado`/`revisar` status. Core intake is
  split into `prepare_scan`/`confirm_scan` phases behind the existing
  `scan_and_save` wrapper.
- PDF text-layer intake and field extraction (issue #2): recognition
  engines now return text per page and per-type extractors ported from
  the Python pipeline propose normalized fields (ISO dates, decimal
  currency) from that text; `scan add --pdf` ingests an existing PDF
  file through the same prepare/confirm flow without modifying the
  original, and NFe access-key check digits join CNPJ validation.
- Payment-block ingestion (issue #4), CLI-first: `block ingest`
  recognizes pages (text layer, then embedded-image OCR when the `ocr`
  feature is configured), classifies and segments them, extracts
  fields, computes deterministic links, splits the PDF by segment and
  files each document; `block list` shows stored blocks. Liquidation
  net-value arithmetic joins the deterministic validations.
- Scanned-page PP-OCR (issue #3) behind the default-off `ocr` feature:
  local PP-OCRv6 models configured via `[ocr] model_dir` (never
  downloaded at runtime), rotation retry mirroring the Python engine,
  used by `scan add` and the terminal interface scan flow when
  configured. The default build is unchanged.

### Removed

- Python application, tests and packaging removed on the `beta` branch
  (still available on `main` until the merge); the Python CI jobs were
  replaced by the Rust-only pipeline with a shell privacy check.
