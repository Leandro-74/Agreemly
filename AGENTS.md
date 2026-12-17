# AGENTS.md

## Project

Agreemly is a local, offline tool for Brazilian public agreement (convênio) document workflows. It creates the convenio folder tree, scans single documents (ADF feeder or flatbed) via the StepBrother crates, ingests payment blocks through the CLI (classification, segmentation, splitting and linking), lets the operator confirm or edit the proposed fields, files each document following the operator naming pattern and catalogs it in SQLite. The former Python application was replaced by this Rust implementation when the beta branch merged into `main` (see issue #1).

The repository is public. Every rule below applies to code, tests, documentation, issues, commits, fixtures and screenshots.

## Language policy

- Code, identifiers, docstrings, comments, commit messages, documentation and issues are written in English.
- The terminal interface (TUI) is written in Brazilian Portuguese. This is an explicit product decision for the end user.
- `README.md` is the main README in English. `README.pt-BR.md` is its Brazilian Portuguese counterpart.
- Both README files link to each other at the top and must be updated in the same commit.

## Privacy and data protection

- Never commit real documents, personal data, names, CNPJ, CPF, addresses, values, bank data, screenshots or extracted text.
- Real sample blocks stay outside the repository. The default local sample folder is not tracked.
- Tests use synthetic values generated at runtime (fake scanners/OCR, fictitious identifiers). Mark synthetic values clearly.
- Documentation uses fictitious examples only.
- Logs must not contain full document text, names, CNPJ or bank data. Log relative workspace identifiers and error categories.
- The application must not send data over the network at runtime. No telemetry, analytics, crash upload or remote logging.
- OCR models are local files. Model downloads are allowed only in development and build scripts, never at runtime.
- The application must not depend on AGPL libraries. The project is MIT licensed and ships single-binary Rust builds.
- `.env` is for secrets only and is ignored by Git. A committed `.env.example` may contain names and fictitious placeholders only.
- Temporary files created for previews must stay inside the workspace cache and be removed when no longer needed.

## Architecture

- `crates/agreemly-core/` contains the headless engine (catalog, store, filing, scanning intake). It must not depend on the CLI or TUI crates.
- `crates/agreemly-tui/` contains the ratatui terminal interface (PT-BR strings). It calls the core through its services, never through SQL directly.
- `crates/agreemly-cli/` contains the clap command line. It calls the same core services as the TUI.
- `store.rs` in the core owns SQLite access (schema v2: v1 tables convenio, payment, document, field, audit, plus additive block-ingestion tables block, page, document_page, link).
- `catalog.rs` owns document type definitions, the standard subfolder layout, required fields and identifier fields.
- `scan.rs` owns the `ScannerBackend` trait; `ocr.rs` owns the `OcrEngine` trait and field provenance.
- `intake.rs` owns the prepare/confirm flow: scan, merge proposals under operator values, validate, file, catalog.
- `block.rs` owns payment-block ingestion: page recognition/classification/segmentation, proposals, splitting and linking; `classify.rs`, `segment.rs` and `link.rs` hold the ported pipeline stages; `extract.rs` holds field extraction from recognized text.
- StepBrother crates are consumed as Git dependencies pinned by tag (`v0.1.1`). Never modify the StepBrother repository from here.
- The database is the source of truth for the catalog; filed PDFs in the convenio tree are the deliverable.
- Scanned source PDFs stay immutable in the workspace scan cache. Never modify them in place.
- PDF assembly must preserve the original page content. Do not re-render pages to create output PDFs.

## Domain glossary

- **Convênio**: agreement that transfers public resources.
- **Pagamento / parcela**: payment block or installment within a convenio.
- **Bloco**: the single scanned PDF received for one payment event.
- **Nota de Liquidação**: document that records the liquidation of a commitment and usually references the commitment, invoice, contract and process.
- **Empenho**: commitment of budget funds.
- **NFe / NFSe**: electronic invoice for goods or services.
- **Ordem de Compra/Serviço**: purchase or service order.
- **Nota de Despesa Extra Orçamentária (NDE)**: extra-budgetary expense note, often a tax retention.
- **Guia**: tax or contribution payment guide (ISS, IRRF, INSS).
- **Relatório / Boletim de Medição**: measurement report for works.
- **Comprovante de Pagamento**: bank or payment receipt.
- **Vínculo**: budget link or funding source, often the convenio or parliamentary amendment.

## Document types

The catalog must cover all document types required by the product, including:

- Nota de Liquidação
- Empenho
- Nota de Anulação de Empenho
- NFe
- NFSe
- Cartão CNPJ
- Ordem de Compra/Serviço
- Nota de Despesa Extra Orçamentária
- Guia de ISS
- Guia de IRRF
- Guia de INSS
- Relatório de Medição
- Boletim de Medição
- Comprovante de Pagamento
- Contrato, aditivo and reajuste
- Licitação
- ART/CRT
- Plano de Trabalho
- Solicitação de Compra/Serviço
- Fotos
- Outro/indefinido

To add a type:

1. Add a `DocumentType` entry in `catalog.rs` with a stable English id, Portuguese labels, standard subfolder (or convenio root), required fields and identifier field.
2. Make sure the identifier/required fields flow through `intake.rs` (the operator form is generated from the catalog; add OCR extraction behind the `OcrEngine` trait when the engine is wired).
3. Add validation in `intake.rs` when the document carries values or identifiers (e.g. CNPJ check digits).
4. Add synthetic tests. Do not use a real document.
5. Update `docs/document-types.md`.
6. Mark the type as `beta` until it has been calibrated on real samples outside the repository.

A document link must never block cataloging. Missing or ambiguous links are flagged for review.

## Precision policy

- Never silently guess a critical value, date, document number or CNPJ.
- Auto-approval requires high confidence, required fields and passed validations.
- Low confidence, missing fields, failed validation and ambiguous links go to review.
- Every field stores its value, source (`user`, `ocr`), confidence and extractor name; page/bounding-box provenance is added when the OCR engine is wired.
- Use deterministic validation first: CNPJ check digits, NFe access key check digits, sums, date order and value consistency.
- A wrong critical value that was auto-approved is a release-blocking bug.

## Coding standards

- Rust stable (edition 2024, see `rust-toolchain.toml`); full type hints on public functions.
- Use `PathBuf`/`Path` for paths and UTF-8 for text files.
- Keep the core testable without a terminal. Run long work (scanning) off the TUI event loop (worker thread).
- Keep service boundaries explicit: core traits for scanning (`ScannerBackend`) and OCR (`OcrEngine`); DTO structs (`FieldInput`, `IntakeRequest`) cross crate boundaries.
- Use parameterized SQL (`rusqlite::params!`). Never build SQL with string interpolation.
- Use SQLite via `rusqlite` (bundled). Enable foreign keys and WAL mode.
- Consume StepBrother crates by pinned Git tag; never vendor or modify them.
- Do not add AGPL dependencies.
- Do not add network clients to runtime dependencies beyond the LAN scanner protocol via StepBrother.
- Format with `cargo fmt`, lint with `cargo clippy` (workspace lints; CI uses `-D warnings`).
- Prefer small, explicit functions over clever abstractions.

## Testing

- Run `cargo test --workspace` before every commit.
- Run `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` before every commit.
- Add a regression test for every bug before or alongside the fix.
- Tests must never download documents or use real data. No physical scanner in tests: use fake backends.
- Generate synthetic data at test time. Keep test values fictitious.
- Test the core without the terminal. Test the TUI state model and rendering (`TestBackend`) without a TTY.
- The privacy check (`scripts/check_privacy.sh`) runs in CI and fails on tracked binary documents or suspicious personal data patterns.

## Commits

- Use Conventional Commits: `<type>(<scope>): <description>`.
- Write descriptions in English, imperative mood, lowercase, no trailing period.
- Keep commits atomic and focused on one logical change.
- Do not mention AI, AI models or agent tools in commits.
- Run tests before each commit.
- Push when the work is complete and tests pass, if a remote is configured.

## Packaging

- Release builds are single binaries from `cargo build --release` (`agreemly`, `agreemly-tui`); no installer bundle exists yet.
- Binaries must run from a plain local folder without administrator rights or a preinstalled runtime.
- The build must not download models or documents during the user's first run; OCR model bundling is future work (see issue #1).
- Linux and Windows development both use Cargo with the pinned lock file (`Cargo.lock`) and the stable toolchain from `rust-toolchain.toml`.
- Keep the build reproducible: pinned toolchain channel and committed lock file.

## Documentation

- Follow the repository README template.
- Keep `README.md` and `README.pt-BR.md` in sync.
- Document known limitations and beta document types.
- Never include real sample data, screenshots or extracted values in documentation.
