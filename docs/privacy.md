# Privacy

Agreemly processes documents that usually contain personal data, bank data and public spending information. The repository is public, so the boundary between local data and published code is strict.

## Repository rules

- Never commit a real PDF, image, database, extracted text, screenshot or spreadsheet.
- Never commit names, CNPJ, CPF, addresses, bank accounts, values or document numbers from real blocks.
- Tests generate synthetic PDFs at runtime. Test values are fictitious.
- Documentation uses fictitious examples only.
- Logs do not contain full text, names, CNPJ or bank data.
- The privacy check runs in CI and blocks tracked binary documents, sensitive directories and CNPJ/CPF-like values outside tests.
- The runtime source must not import network clients.

## Local samples

Real sample blocks stay outside the repository. The recommended workflow is:

1. Keep the PDFs in a folder outside the project.
2. Import them into a local workspace.
3. Never copy extracted text into an issue, commit or documentation file.
4. Delete temporary previews when they are no longer needed.

The workspace is local. SQLite is not reliable over network shares, so keep it on a local disk.

## Runtime network

- OCR runs locally with ONNX Runtime.
- Models are local files bundled with the portable build.
- No telemetry, analytics, crash upload or remote logging.
- Model downloads are allowed only in development or build scripts, never during normal use.

## Logs

Use relative block/document identifiers and error categories. Do not log page text or extracted values at INFO level. Debug logs stay in the local workspace and must not be attached to public issues.

## Data lifecycle

- The original PDF is copied once and kept immutable.
- The database stores the catalog and the OCR cache.
- Exported PDFs are derived files and can be regenerated.
- Deleting a block removes its catalog rows. The original file and exported files must be removed explicitly by the user.
