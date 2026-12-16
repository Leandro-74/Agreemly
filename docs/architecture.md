# Architecture

Agreemly (Rust, `beta` branch) is split into a headless core, a command line and a terminal interface. The core owns all document logic and does not depend on the UI or CLI crates. The interface and the CLI call the same core services.

## Layers

```text
crates/
├── agreemly-core/       # catalog, store, filing, scanning, intake
├── agreemly-cli/        # clap commands: doctor, types, convenio, scan, tui
└── agreemly-tui/        # ratatui interface (PT-BR) + standalone binary
```

Core modules:

- `catalog.rs` — document type catalog (22 types), standard convenio subfolders, required/identifier fields and beta flags.
- `store.rs` — SQLite store (schema v1, WAL, foreign keys, parameterized queries).
- `filing.rs` — convenio folder-tree scaffold and operator file naming.
- `paths.rs` — workspace and convenios roots, scanner configuration.
- `scan.rs` — `ScannerBackend` trait and the StepBrother-backed production backend.
- `ocr.rs` — `OcrEngine` trait, field provenance (`FieldInput`) and the placeholder engine pending ONNX wiring.
- `intake.rs` — `prepare_scan`/`confirm_scan` flow, validation and approval status.

## Scanning

Scanning is provided by the sister project StepBrother, consumed as Git dependencies pinned by tag (`stepbrother-core`, `stepbrother-escl`, `stepbrother-api`); that repository is never modified from here. The protocol is eSCL/AirScan over the LAN (HTTP/HTTPS). Sources: flatbed (`Platen`), ADF simplex/duplex, and `auto` (ADF when paper is loaded). Device capabilities are read first and the requested settings (source, DPI, color, page size, format) are validated against them before a job starts. Pages stream back until the batch ends; the PDF is assembled by embedding the JPEG pages without re-encoding (a single native PDF page is passed through). The device URL comes from the workspace `config.toml` (`[scanner]`), `AGREEMLY_SCANNER_URL`, or CLI flags.

## Intake flow

1. **Convenio**: registration creates the standard folder tree under the convenios root (`Documents/Convênios` by default).
2. **Form**: the operator picks the document type (catalog-driven fields), scan source and optional parcela, and may pre-fill field values.
3. **Prepare**: `prepare_scan` validates settings, scans, assembles the PDF into the workspace scan cache and merges OCR proposals under the operator values. Nothing is filed yet.
4. **Review**: the operator confirms or edits the proposed fields (terminal interface review step, or CLI flags). Discarding deletes the cached scan.
5. **Confirm**: `confirm_scan` re-validates, computes the status (`aprovado`, or `revisar` for beta types and missing/invalid fields), writes the filed PDF atomically into the type subfolder (or convenio root) using the operator naming pattern, and stores the document, fields and audit entry.

The former Python block pipeline (hash a payment-block PDF, split it, classify pages, segment, link documents) is not ported yet; it remains on `main` until the beta is merged. See issue #1.

## Data model

SQLite is the source of truth. Schema v1 tables:

- `convenio` (numero, modalidade, physical folder path)
- `payment` (convenio, parcela)
- `document` (convenio, payment, type, status, filed path)
- `field` (name, value, source, confidence)
- `audit`

Every field stores its value, source (`user`, `ocr`, ...) and confidence; page/bounding-box provenance will be added when the OCR engine is wired. The scanned source PDF is kept immutable in the workspace scan cache. Filed PDFs in the convenio tree are the operator deliverable.

## Precision policy

- Operator values always override OCR proposals; nothing critical is silently guessed.
- `aprovado` requires a stable catalog type, all required fields and passed validations (e.g. CNPJ check digits).
- Beta types, missing fields and failed validations are filed but flagged `revisar`.
- A wrong critical value that was auto-approved is a release-blocking bug.

## OCR

The engine sits behind the `OcrEngine` trait in `core`; the ONNX PP-OCR wiring is pending (issue #1), so proposals currently come from operator input only. When wired, models will be local files from the workspace/build, never downloaded at runtime and never committed.

## Privacy boundary

The application sends no document over the network; the only network endpoint is the scanner on the LAN. There is no telemetry, remote logging or crash upload. Real samples stay outside the repository. Tests use synthetic data with fake scanners/OCR. Scan caches live inside the workspace, and discarded scans are deleted.
