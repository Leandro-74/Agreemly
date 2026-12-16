<h1 align="center">Agreemly</h1>

<p align="center">
  Local desktop tool to split, classify, extract and catalog documents from Brazilian public agreements.
</p>

<p align="center">
  <a href="README.md">English</a> | <a href="README.pt-BR.md">Português</a>
</p>

> ⚠️ Early development. Do not use the output for official accountability without human review.

> **Rust rewrite in progress:** the `beta` branch contains a Rust reimplementation (core library + CLI) that links the StepBrother scanning crates directly, creates the standard convenio folder tree under `Documents/Convênios`, and files scanned documents by type with operator-confirmed fields. Its ratatui interface (`agreemly tui`) runs the same intake flow interactively, with a review step where the operator confirms or edits the proposed fields before saving. The Python application on `main` remains the reference build until the beta is validated. See [issue #1](https://github.com/Leandro-74/Agreemly/issues/1) and `docs/STATUS.md`.

## About

Agreemly receives a single scanned PDF that represents a payment block from a public agreement. It separates the block into individual documents, classifies each document, extracts key fields and records the links between documents in a local SQLite database. The result is an organized folder tree and a searchable catalog.

The tool is designed for Brazilian municipal accounting workflows, including transferências especiais, emendas impositivas, convênios simplificados and fundo a fundo transfers. It runs entirely on the local machine. No document is uploaded to a server.

## Features

- Keep the original PDF unchanged and work from a local copy.
- Split a scanned block into individual PDFs without re-encoding pages.
- Classify pages and group them into documents, including continuation pages.
- Extract values, dates, document numbers, CNPJ and process identifiers.
- Detect links between liquidation notes, commitments, invoices, measurement reports, tax notes and payment receipts.
- Store the catalog in SQLite with full-text search.
- Review low-confidence results in a terminal interface.
- Export an organized folder tree for filing and later manual entry in the transparency portal.
- Reuse OCR results through a local page cache.

## Requirements

- Python 3.12
- Windows 10/11 or Linux
- 4 GB of RAM or more
- No internet connection at runtime

## Installation

```bash
git clone https://github.com/OWNER/agreemly.git
cd agreemly
uv sync --all-extras
uv run agreemly doctor
```

### Windows portable build

Run the build on Windows:

```powershell
./scripts/build_windows.ps1
```

The result is `dist/agreemly-windows.zip`. Extract it to a local folder and run `agreemly.exe`. No administrator rights are required. The OCR models are included and the application works offline.

## Usage

```bash
uv run agreemly
```

The terminal interface opens. On the first run, choose a workspace folder. The workspace holds the database, original PDFs, review files and exports.

### First run

1. Create or choose a workspace.
2. Register a convenio.
3. Add a payment block PDF.
4. Wait for OCR and classification.
5. Review the proposed documents and links.
6. Export the approved documents.

### Options

- `agreemly doctor`: check the environment, database and OCR models.
- `agreemly init PATH`: create a workspace at `PATH`.
- `agreemly ingest FILE`: process a block without opening the TUI.
- `agreemly list`: list blocks and documents.
- `agreemly export BLOCK`: export an approved block.
- `agreemly convenio add NUMBER`: register a convenio.
- `agreemly convenio list`: list convenios.

## Project structure

```text
agreemly/
├── src/agreemly/      # application code
├── tests/             # synthetic tests, no real documents
├── docs/              # architecture, types, privacy and evaluation
├── profiles/          # layout profiles without real data
├── scripts/           # maintenance and packaging scripts
├── README.md
└── README.pt-BR.md
```

## How it works

1. The PDF is hashed and copied to the workspace.
2. Each page is checked for a text layer. Scanned pages go through local OCR.
3. Page text and layout features feed the document classifier.
4. Sequential pages are grouped into documents, including continuation pages.
5. Fields and identifiers are extracted and validated.
6. A link engine compares identifiers, values, dates and CNPJ.
7. Low-confidence results are sent to review.
8. Approved documents are exported as individual PDFs.

## Privacy

This project is public. Real documents, personal data, CNPJ, values, names and screenshots must never be committed. Samples stay outside the repository. Tests use synthetic data generated at runtime.

The application does not send data over the network. OCR models are local files bundled with the distribution.

## Documentation

- [Architecture](docs/architecture.md)
- [Document types](docs/document-types.md)
- [Privacy](docs/privacy.md)
- [Evaluation](docs/evaluation.md)

## Troubleshooting

- **OCR model not found**: run `agreemly doctor` and follow the model setup instructions.
- **Terminal shows broken characters**: use Windows Terminal or a UTF-8 terminal.
- **PDF is encrypted**: remove the password in a local copy before importing.
- **Workspace on a network drive**: move it to a local disk. SQLite is not reliable over network shares.

## Contributing

Found a bug or have an idea? Open an [issue](https://github.com/OWNER/agreemly/issues) or send a pull request. Never attach real documents to an issue.

## License

This project is licensed under the MIT license. See the [LICENSE](LICENSE) file for details.
