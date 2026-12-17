# Architecture

Agreemly (Rust, `beta` branch) is split into a headless core, a command line and a terminal interface. The core owns all document logic and does not depend on the UI or CLI crates. The interface and the CLI call the same core services.

## Layers

```text
crates/
├── agreemly-core/       # catalog, store, filing, scanning, intake
├── agreemly-cli/        # clap commands: doctor, types, convenio, scan, block, tui
└── agreemly-tui/        # ratatui interface (PT-BR) + standalone binary
```

Core modules:

- `catalog.rs` — document type catalog (22 types), standard convenio subfolders, required/identifier fields and beta flags.
- `store.rs` — SQLite store (schema v1, WAL, foreign keys, parameterized queries).
- `filing.rs` — convenio folder-tree scaffold and operator file naming.
- `paths.rs` — workspace and convenios roots, scanner configuration.
- `scan.rs` — `ScannerBackend` trait and the StepBrother-backed production backend.
- `ocr.rs` — `OcrEngine` trait (recognized text per page), field provenance (`FieldInput`), the PDF text-layer engine, the placeholder engine, and the feature-gated PP-OCR engine (`PpOcrEngine`, `ocr` feature).
- `extract.rs` — field extraction from recognized text: BRL/date/CNPJ/NFe-key parsers and per-type extractors ported from the Python pipeline.
- `intake.rs` — `prepare_scan`/`prepare_pdf`/`confirm_scan` flow, validation and approval status.
- `classify.rs` / `segment.rs` / `link.rs` — page classification, segmentation and deterministic linking ported from the Python pipeline.
- `block.rs` — payment-block `prepare_block`/`confirm_block`: per-page recognition (text layer, then embedded-image OCR), classification, segmentation, field extraction, PDF splitting and filing per segment.

## Scanning

Scanning is provided by the sister project StepBrother, consumed as Git dependencies pinned by tag (`stepbrother-core`, `stepbrother-escl`, `stepbrother-api`); that repository is never modified from here. The protocol is eSCL/AirScan over the LAN (HTTP/HTTPS). Sources: flatbed (`Platen`), ADF simplex/duplex, and `auto` (ADF when paper is loaded). Device capabilities are read first and the requested settings (source, DPI, color, page size, format) are validated against them before a job starts. Pages stream back until the batch ends; the PDF is assembled by embedding the JPEG pages without re-encoding (a single native PDF page is passed through). The device URL comes from the workspace `config.toml` (`[scanner]`), `AGREEMLY_SCANNER_URL`, or CLI flags.

## Intake flow

1. **Convenio**: registration creates the standard folder tree under the convenios root (`Documents/Convênios` by default).
2. **Form**: the operator picks the document type (catalog-driven fields), scan source and optional parcela, and may pre-fill field values.
3. **Prepare**: `prepare_scan` validates settings, scans, assembles the PDF into the workspace scan cache and merges text proposals under the operator values. The same flow exists for an existing PDF file (`prepare_pdf`, CLI `scan add --pdf`): the file is copied into the scan cache (the original is never modified) and proposals come from its text layer. Nothing is filed yet.
4. **Review**: in the terminal interface the operator confirms or edits the proposed fields before saving (discarding deletes the cached scan). The CLI has no review step: flags/`--field` values are the operator's pre-supplied confirmed values and are filed immediately; block proposals are printed and filed without interactive review.
5. **Confirm**: `confirm_scan` re-validates, computes the status (`aprovado`, or `revisar` for beta types and missing/invalid fields), writes the filed PDF atomically into the type subfolder (or convenio root) using the operator naming pattern, and stores the document, fields and audit entry.

Block ingestion (`agreemly block ingest`, CLI-first) follows the former Python pipeline: hash the block PDF (original cached by hash, never modified), recognize pages (text layer first; embedded-image OCR when the `ocr` feature is configured), classify and segment pages, extract fields per segment, compute deterministic links, then split and file each segment through `confirm_scan`. Stored pages are reused when the same hash is prepared again. There is no interactive block review queue yet. See issue #1.

## Data model

SQLite is the source of truth. Schema v1 tables:

- `convenio` (numero, modalidade, physical folder path)
- `payment` (convenio, parcela)
- `document` (convenio, payment, type, status, filed path)
- `field` (name, value, source, confidence)
- `audit`
- `block` / `page` / `document_page` / `link` (block ingestion, additive)

Every field stores its value, source (`user`, `text-layer`, `ppocr`, ...) and confidence; page/bounding-box provenance is not recorded yet. The source PDF is kept immutable in the workspace scan cache. Filed PDFs in the convenio tree are the operator deliverable.

## Precision policy

- Operator values always override text-layer/OCR proposals; nothing critical is silently guessed.
- `aprovado` requires a stable catalog type, all required fields and passed validations (e.g. CNPJ and NFe access-key check digits).
- Beta types, missing fields and failed validations are filed but flagged `revisar`.
- A wrong critical value that was auto-approved is a release-blocking bug.

## OCR

Recognition sits behind the `OcrEngine` trait in `core`: an engine returns recognized text per page and `extract.rs` proposes fields from it. The text-layer engine reads embedded PDF text (pages with at least 40 non-whitespace characters, confidence 1.0, source `text-layer`). The PP-OCR engine (`PpOcrEngine`, behind the default-off `ocr` feature, `oar-ocr` over ONNX Runtime) recognizes scanned page images with local PP-OCRv6 models from the configured `[ocr] model_dir` (source `ppocr`, rotation retry like the Python engine); models are never downloaded at runtime and never committed, and the default build needs neither the feature nor the models. The placeholder engine remains the fallback when no OCR is configured.

## Privacy boundary

The application sends no document over the network; the only network endpoint is the scanner on the LAN. There is no telemetry, remote logging or crash upload. Real samples stay outside the repository. Tests use synthetic data with fake scanners/OCR. Scan caches live inside the workspace, and discarded scans are deleted.
