# Status

Living state file. Rewrite at the end of each session; do not append logs.

## Current state

- Branch `main`: the Rust rewrite (developed on `beta` from `9b55f9e`) was
  merged into `main` at `c6b842f` (fast-forward) after the pre-merge
  review rounds, replacing the former Python application (issue #1).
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
  backed by the core `prepare_scan`/`confirm_scan` split. The former
  Python application, tests and packaging were removed on the beta
  branch (`490c380`) and replaced on `main` by the merge at `c6b842f`.
- Text-first extraction (issue #2, closed): recognition engines return
  text per page (`OcrEngine::recognize`) and `extract.rs` proposes
  normalized fields per document type (label search plus BRL/date/CNPJ/
  NFe-key parsers ported from the Python pipeline), with NFe access-key
  check digits validated alongside CNPJ at confirm time. Born-digital
  PDFs can be ingested without scanning via `scan add --pdf`
  (`prepare_pdf`: the file is copied into the workspace scan cache, the
  original is never modified, proposals come from the PDF text layer
  through `pdf-extract`, pages under 40 non-whitespace characters
  propose nothing).
- Scanned-page PP-OCR (issue #3, closed): behind the default-off `ocr`
  feature, `PpOcrEngine` (oar-ocr over ONNX Runtime) recognizes scanned
  page images from local PP-OCRv6 models in `[ocr] model_dir` (never
  downloaded at runtime, never committed), with the Python engine's
  rotation-retry heuristic. The CLI, the TUI scan worker and `doctor`
  use/report it when configured; the default build is unchanged.
  Calibrated on 2026-12-17 against a real empenho page scanned via ADF
  at 300 DPI: every required field was proposed from the OCR source
  and passed validation (values deliberately not recorded here).
- Block ingestion (issue #4, closed): `block ingest`/`block list`
  (CLI-first) recognize pages (text layer, then embedded-image OCR
  when configured), classify and segment them with the Python
  pipeline's rules, extract fields, compute deterministic links,
  split the PDF by segment preserving page content, and file each
  segment through `confirm_scan` (now also gated on proposal
  confidence). Originals are cached by content hash; stored pages
  are reused on re-prepare. Additive schema tables: `block`, `page`,
  `document_page`, `link`.
- Physical validation on 2026-12-17 (Windows, Brother DCP-T820DW over
  eSCL): `doctor` mDNS discovery, CLI ADF simplex scan (2 pages) and
  flatbed scan (1 page) filed and cataloged, and the ratatui interface
  exercised in a real terminal (blank-page scan, review, confirm,
  terminal restore). ADF duplex was not exercised on hardware.

## Verification

| System | Commit | Checks run | Result |
| --- | --- | --- | --- |
| Windows (this machine) | `c6b842f` (main) | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `--features ocr` variants for core/CLI/TUI (exit 0), `cargo test --workspace` (69 passed: CLI 2, core 54, TUI 13), `bash scripts/check_privacy.sh` (exit 0); release builds verified (`agreemly`/`agreemly-tui`, default and `--features ocr`, project icon embedded on Windows). GitHub CI passed at `942920c` (run 50074524803, beta), at `ecb6b6e` (run 50093038435, beta) and at `c6b842f` on `main` (run 50096859032), each on `windows-latest` and `ubuntu-latest` including the `--features ocr` steps | Pass on 2026-12-17 (local + GitHub CI) |
| Windows + physical scanner | `1a86c70` (beta) | Brother DCP-T820DW via eSCL in a temp workspace (fictitious convenio): `doctor` discovery; CLI `scan add --source adf` (200 DPI, 2 pages, filed `aprovado`); CLI `--source platen` (1 page, filed `aprovado`); TUI in Windows Terminal: convenio select, form, background ADF scan of a blank page, review, confirm (`aprovado`), quit with terminal restored. Filed PDFs and catalog rows verified on disk/SQLite (3 documents). No device address or serial recorded here | Pass on 2026-12-17 (physical scan + real terminal; duplex ADF and non-blank TUI scan unverified) |
| Windows + OCR calibration | `8313475` (beta) | Ignored PP-OCR smoke test with dev-only local models (outside the repo; hashes verified against the oar-ocr registry) on a real scanned JPEG; CLI `--features ocr` ADF scan (300 DPI) of an operator-supplied real empenho page with `[ocr]` models configured and no operator fields: numero/data/valor/cnpj all proposed from the `ppocr` source, validation passed, filed `aprovado`. Extracted values were not printed into committed artifacts | Pass on 2026-12-17 (one layout calibrated; values not manually eyeballed) |
| Linux | `c6b842f` (main) | GitHub CI run 50096859032: Rust-only job (privacy check, fmt, clippy `-D warnings`, test, plus `--features ocr` clippy/test for core/CLI/TUI) on `ubuntu-latest` | Pass on 2026-12-17 (GitHub; not run locally) |
| Python (former main) | `9b55f9e` | Replaced on `main` by the Rust merge at `c6b842f` (app, tests, packaging, lockfile removed). Last verified on the former `main` by GitHub CI run 46683722475 (2026-12-01); never run locally on this machine (`uv` missing, system Python 3.11) | **Removed from main** |

## Work in progress / next steps

- Issue #1 (this rewrite) is complete: the beta branch passed four
  pre-merge review rounds (all confirmed Blockers/Majors fixed,
  remaining Minors/Nits fixed or filed as follow-ups #5–#7) and merged
  into `main` at `c6b842f`. Main-path physical scanning (ADF
  simplex/flatbed), real-terminal TUI use and one-layout OCR
  calibration were validated on 2026-12-17; remaining manual checks
  are listed under gaps. Interface/flow refinement
  (TUI block review queue, PDF intake in the TUI) is deferred to
  post-merge iterations by decision.
- Issue #2 (PDF text-layer extraction and intake) is closed:
  `2c727fa` + `135ff96`, verified above.
- Issue #3 (feature-gated PP-OCR for scanned pages) is closed:
  `383d7a9` + `adab306` + `8313475`, verified above.
- Issue #4 (block ingestion) is closed: `e414850` + `cd3c97f` +
  `72a3d8d` + `a3fa068` + `942920c`, verified above. CLI smoke on a
  synthetic 3-document block and on a real scanned blank-page PDF
  (embedded-image OCR path) both filed segments with links;
  classification/segmentation calibration is synthetic-fixture based.
- Follow-ups: #5 (page rendering for scanned-image PDFs), #6 (TUI
  block review queue and PDF intake), #7 (post-merge hardening:
  TUI OCR engine caching, OCR field-confidence scaling, optional
  extractor parity fields, exact toolchain pinning evaluation).
- Development continues on `main`; the merged `beta` branch was deleted.

## Blockers and gaps

- Physical scanning is verified for ADF simplex and flatbed on one
  Brother model; ADF duplex is verified only through fake backends.
- Scanned-page OCR requires the optional `ocr` build feature plus
  local models; without them, scan flows return no text and intake
  relies on operator-confirmed fields. OCR quality is calibrated for
  one real empenho layout only; extracted values were not manually
  eyeballed, so operator review remains the safety net. The TUI has
  no PDF intake or block review queue yet, and block ingestion is
  CLI-first (proposals file directly without interactive review).
- Block classification/segmentation is calibrated only on synthetic
  fixtures; scanned-image PDF pages are OCRed from embedded images
  only (no page rendering), so image-less scanned PDFs (e.g. JBIG2 or
  vector-only pages) propose nothing for those pages. Real-block
  calibration on operator samples outside the repository is pending.
- Linux is verified for the Rust workspace only through CI, not on a local machine.
- The interactive TUI was exercised once in a real Windows terminal
  (blank-page ADF scan through review/confirm, clean exit/restore).
  Other terminal sizes, Ctrl+C during a scan, and non-blank TUI scans
  remain unverified manually.
