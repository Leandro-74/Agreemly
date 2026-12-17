# Privacy

Agreemly processes documents that usually contain personal data, bank data and public spending information. The repository is public, so the boundary between local data and published code is strict.

## Repository rules

- Never commit a real PDF, image, database, extracted text, screenshot or spreadsheet.
- Never commit names, CNPJ, CPF, addresses, bank accounts, values or document numbers from real blocks.
- Tests use synthetic data generated at runtime (fake scanners/OCR, fictitious identifiers). Test values are fictitious.
- Documentation uses fictitious examples only.
- Logs do not contain full text, names, CNPJ or bank data.
- The privacy check runs in CI and blocks tracked binary files, sensitive directories, tracked env files (except `.env.example`, which is content-scanned) and CNPJ/CPF-like values in any tracked text file — tests generate such values at runtime instead of containing literals.
- Runtime crates must not add network clients beyond the LAN scanner protocol provided by the StepBrother crates. CI enforces this in `crates/*/src`.

## Local samples

Real sample blocks stay outside the repository. The recommended workflow is:

1. Keep the PDFs in a folder outside the project.
2. Import them into a local workspace.
3. Never copy extracted text into an issue, commit or documentation file.
4. Delete temporary previews when they are no longer needed.

The workspace is local. SQLite is not reliable over network shares, so keep it on a local disk.

## Runtime network

- The only runtime network endpoint is the scanner on the LAN (eSCL/AirScan).
- OCR runs locally with ONNX Runtime (optional `ocr` build feature); model files are local files supplied by the operator, never downloaded at runtime and never committed.
- No telemetry, analytics, crash upload or remote logging.

## Logs

Use relative block/document identifiers and error categories. Do not log page text or extracted values at INFO level. Debug logs stay in the local workspace and must not be attached to public issues.

## Data lifecycle

- Scanned source PDFs are kept immutable in the workspace scan cache; discarded scans are deleted.
- The database stores convenios, documents, fields with provenance and the audit trail.
- Filed PDFs in the convenio tree are the operator deliverable; catalog rows point to them.
- Removing files or catalog rows is manual for now (there is no delete command yet).
