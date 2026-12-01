# AGENTS.md

## Project

Agreemly is a local, offline tool for Brazilian public agreement (convênio) document workflows. It receives a scanned payment block as a single PDF, splits it into individual documents, classifies each document, extracts key fields, detects links between documents, stores the catalog in SQLite and exports an organized folder tree.

The repository is public. Every rule below applies to code, tests, documentation, issues, commits, fixtures and screenshots.

## Language policy

- Code, identifiers, docstrings, comments, commit messages, documentation and issues are written in English.
- The terminal interface (TUI) is written in Brazilian Portuguese. This is an explicit product decision for the end user.
- `README.md` is the main README in English. `README.pt-BR.md` is its Brazilian Portuguese counterpart.
- Both README files link to each other at the top and must be updated in the same commit.

## Privacy and data protection

- Never commit real documents, personal data, names, CNPJ, CPF, addresses, values, bank data, screenshots or extracted text.
- Real sample blocks stay outside the repository. The default local sample folder is not tracked.
- Tests use synthetic PDFs and synthetic values generated at runtime. Mark synthetic values clearly.
- Documentation uses fictitious examples only.
- Logs must not contain full document text, names, CNPJ or bank data. Log relative workspace identifiers and error categories.
- The application must not send data over the network at runtime. No telemetry, analytics, crash upload or remote logging.
- OCR models are local files. Model downloads are allowed only in development and build scripts, never at runtime.
- The application must not depend on AGPL libraries. The project is MIT licensed and distributes a portable Windows build.
- `.env` is for secrets only and is ignored by Git. A committed `.env.example` may contain names and fictitious placeholders only.
- Temporary files created for previews must stay inside the workspace cache and be removed when no longer needed.

## Architecture

- `src/agreemly/core/` contains the headless engine. It must not import Textual or Typer.
- `src/agreemly/tui/` contains the Textual interface. It calls the core through services, never through SQL directly.
- `src/agreemly/cli.py` contains the Typer command line. It calls the same services as the TUI.
- `src/agreemly/core/store/` owns SQLite access and migrations.
- `src/agreemly/core/catalog/` owns document type definitions, page signatures and expected sequences.
- `src/agreemly/core/ocr/` owns OCR engines behind a common interface.
- `src/agreemly/core/export/` owns PDF splitting and folder output.
- `profiles/` contains layout profiles without real data. User-specific overrides live in the workspace, not in the repository.
- The database is the source of truth. Exported folders are a derived artifact.
- The original PDF is immutable. Never modify it in place.
- PDF page extraction must preserve the original page content. Do not re-render pages to create output PDFs.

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

1. Add a `DocumentType` entry with a stable English id, Portuguese label, folder name, page signatures, required fields and identifier schemes.
2. Add extraction rules in `core/extract/` if the generic extractor is not enough.
3. Add validation rules in `core/validate.py` when the document carries values or identifiers.
4. Add synthetic tests. Do not use a real document.
5. Update `docs/document-types.md`.
6. Mark the type as `beta` until it has been calibrated on real samples outside the repository.

A document link must never block cataloging. Missing or ambiguous links are flagged for review.

## Precision policy

- Never silently guess a critical value, date, document number or CNPJ.
- Auto-approval requires high confidence, required fields and passed validations.
- Low confidence, missing fields, failed validation and ambiguous links go to review.
- Every extracted field stores its page, source text, bounding box when available, confidence and extractor version.
- Use deterministic validation first: CNPJ check digits, NFe access key check digits, sums, date order and value consistency.
- A wrong critical value that was auto-approved is a release-blocking bug.

## Coding standards

- Python 3.12, full type hints on public functions.
- Use `pathlib` for paths and UTF-8 for text files.
- Keep the core synchronous and testable. Run long work in TUI workers.
- Use Pydantic models at service boundaries.
- Use parameterized SQL. Never build SQL with string interpolation.
- Use `sqlite3` from the standard library. Enable foreign keys and WAL mode.
- Use `pypdfium2` for rendering and text extraction, and `pypdf` for page splitting.
- Do not add PyMuPDF or other AGPL dependencies.
- Do not add network clients to runtime dependencies.
- Format and lint with `ruff`. Type-check with `mypy`.
- Prefer small, explicit functions over clever abstractions.

## Testing

- Run `uv run pytest` before every commit.
- Run `uv run ruff check src tests scripts` and `uv run mypy src` before every commit.
- Add a regression test for every bug before or alongside the fix.
- Tests must never download documents or use real data.
- Generate synthetic PDFs at test time. Keep test values fictitious.
- Test the core without Textual. Use Textual pilot tests only for UI behavior.
- The privacy check runs in CI and fails on tracked binary documents or suspicious personal data patterns.

## Commits

- Use Conventional Commits: `<type>(<scope>): <description>`.
- Write descriptions in English, imperative mood, lowercase, no trailing period.
- Keep commits atomic and focused on one logical change.
- Do not mention AI, AI models or agent tools in commits.
- Run tests before each commit.
- Push when the work is complete and tests pass, if a remote is configured.

## Packaging

- Windows distribution is a portable ZIP built with PyInstaller in one-folder mode.
- Include the Python runtime, OCR models and a launcher. Do not require administrator rights.
- Use `scripts/build_windows.ps1` and `scripts/prepare_models.py`. The build may download OCR models; the user's first run must not.
- The build must not download models or documents during the user's first run.
- Linux development uses `uv`. The portable Windows build does not require `uv` or Python on the target machine.
- Keep the build reproducible with a pinned Python version and lock file.

## Documentation

- Follow the repository README template.
- Keep `README.md` and `README.pt-BR.md` in sync.
- Document known limitations and beta document types.
- Never include real sample data, screenshots or extracted values in documentation.
