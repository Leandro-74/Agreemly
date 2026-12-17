<h1 align="center">Agreemly</h1>

<p align="center">
  Local tool to create convenio folder trees, scan, catalog and file documents from Brazilian public agreements.
</p>

<p align="center">
  <img src="assets/logo.png" alt="Agreemly logo" width="160">
</p>

<p align="center">
  <a href="README.md">English</a> | <a href="README.pt-BR.md">Português</a>
</p>

> ⚠️ Early development. Do not use the output for official accountability without human review.

> **Rust rewrite:** Agreemly is implemented in Rust (core library, CLI and terminal interface) linking the StepBrother scanning crates directly, creating the standard convenio folder tree under `Documents/Convênios`, and filing documents by type with operator-confirmed fields. The ratatui interface (`agreemly tui`) runs the intake flow interactively, with a review step in which the operator confirms or edits the proposed fields before saving. The former Python application was replaced by this rewrite when the beta branch merged into `main` (see [issue #1](https://github.com/Leandro-74/Agreemly/issues/1) and `docs/STATUS.md`).

## About

Agreemly organizes documents from Brazilian public agreements (convênios) on the local machine. The intake covers one document at a time (plus payment blocks via `block ingest`): you create a convenio (its standard folder tree is created for you), pick a document type, scan the document on an ADF feeder or flatbed scanner, confirm or edit the proposed fields, and the software files the PDF into the convenio tree and catalogs it in a local SQLite database with full field provenance.

The tool is designed for Brazilian municipal accounting workflows, including transferências especiais, emendas impositivas, convênios simplificados and fundo a fundo transfers. Everything runs locally. Documents are never uploaded to a server; scanning talks only to the scanner on the LAN (eSCL/AirScan).

## Features

- Create a convenio and its standard folder tree (11 type subfolders) under `Documents/Convênios` by default; the root is configurable.
- Scan single documents by type from the ADF (simplex or duplex) or the flatbed, through the StepBrother eSCL crates linked as a library.
- Confirm or edit proposed fields before saving in the terminal interface; on the CLI, flags are the operator's pre-supplied values filed immediately. Operator values always override OCR proposals.
- File documents following the operator pattern: type subfolder (or the convenio root) and `{identifier} - {document label}.pdf` file names, collision-safe.
- Catalog everything in SQLite (WAL, foreign keys, parameterized queries) with field source/confidence and an audit trail.
- Send beta types and documents with missing or invalid required fields to review (`revisar`) instead of silently approving them.
- Work fully offline at runtime. Discarding a reviewed scan deletes its cached copy.

## Requirements

- Rust stable toolchain (edition 2024) to build
- Windows 10/11 or Linux
- An eSCL/AirScan network scanner on the LAN (only when scanning)
- 4 GB of RAM or more
- No internet connection at runtime

## Installation

```bash
git clone https://github.com/Leandro-74/Agreemly.git
cd Agreemly
cargo build --release
cargo run -p agreemly-cli -- doctor
```

The build produces `agreemly` and `agreemly-tui` binaries under `target/release/`. Copy them to a local folder and run them directly; no administrator rights are required. There is no installer bundle yet.

## Usage

```bash
cargo run -p agreemly-cli -- tui
# or, after building:
./target/release/agreemly tui
```

The terminal interface opens on the convenio list. The workspace (database, scan cache, logs) defaults to `Documents/Agreemly` and can be overridden with `--workspace` or `AGREEMLY_WORKSPACE`. Convenio folders default to `Documents/Convênios` (`--convenios-dir` or `AGREEMLY_CONVENIOS_DIR`).

### First run

1. Configure the scanner: set `[scanner] device_url` in the workspace `config.toml`, the `AGREEMLY_SCANNER_URL` environment variable, or pass `--device`. `agreemly doctor` discovers eSCL scanners on the LAN by mDNS.
2. Register a convenio (press `n` in the interface or run `agreemly convenio add NUMERO`). Its folder tree is created with the standard subfolders.
3. Add a document: choose the type, scan source and fields, then scan.
4. In the terminal interface review step, confirm or correct the proposed fields before saving (the CLI commands file immediately; see below).

### CLI equivalent

```bash
cargo run -p agreemly-cli -- scan add \
  --convenio 0001/2099 --type nota_empenho --source adf \
  --numero 0002-1-2099 --field data=05/01/2099 --field valor=1.000,00
```

An existing born-digital PDF can be ingested without scanning; field proposals then come from its text layer, and `--numero`/`--field` still override them:

```bash
cargo run -p agreemly-cli -- scan add \
  --convenio 0001/2099 --type nfe --pdf ./documento.pdf
```

Scanned pages can be OCRed when Agreemly is built with the `ocr` feature (`cargo build -p agreemly-cli --features ocr`) and `[ocr] model_dir` in the workspace `config.toml` points to local PP-OCRv6 model files (`pp-ocrv6_small_det.onnx`, `pp-ocrv6_small_rec.onnx`, `ppocrv6_dict.txt`). Models are never downloaded at runtime. When no `[ocr] model_dir` is configured, scans rely on operator input as before; a configured OCR setup that cannot be used (build without the `ocr` feature, or missing/unloadable model files) is an error, never a silent fallback. `agreemly doctor` reports the OCR state.

### Commands

- `agreemly doctor`: check paths, database, scanner configuration and discover scanners.
- `agreemly tui`: open the interactive terminal interface.
- `agreemly types`: list the document type catalog.
- `agreemly convenio add NUMERO`: register a convenio and create its folder tree.
- `agreemly convenio list`: list convenios.
- `agreemly scan add ...`: scan (or ingest with `--pdf`) and file one document from the command line.
- `agreemly block ingest --pdf ... --convenio ...`: ingest a payment-block PDF — pages are classified/segmented, fields proposed, links computed, and each segment split and filed. `agreemly block list` shows stored blocks.

## Project structure

```text
agreemly/
├── crates/
│   ├── agreemly-core/   # catalog, store, filing, scanning intake
│   ├── agreemly-cli/    # clap command line
│   └── agreemly-tui/    # ratatui terminal interface
├── docs/                # architecture, types, privacy, evaluation, status
├── scripts/             # privacy check
├── README.md
└── README.pt-BR.md
```

## How it works

1. Registering a convenio creates its folder tree under the convenios root.
2. Scanner capabilities are read and the requested settings (source, DPI, color, page size, format) are validated against them.
3. Pages are streamed from the scanner (ADF until the feeder is empty; one page on the flatbed) and assembled into a PDF by embedding the JPEG pages without re-encoding.
4. The source PDF (scanned, or copied from the `--pdf` file; the original is never modified) is kept in the workspace scan cache. Field proposals come from recognized text — the PDF text layer when present, or PP-OCR on scanned pages when the `ocr` feature and `[ocr] model_dir` are enabled — and are merged under the operator's values.
5. In the terminal interface review step the operator confirms or edits the fields; nothing is filed before confirmation there. The CLI commands (`scan add`, `block ingest`) file immediately with operator-supplied/proposed values.
6. Validation (required fields, CNPJ and NFe access-key check digits) decides between `aprovado` and `revisar`; beta types always go to review.
7. The filed PDF is written atomically (temporary file plus rename) into the type subfolder or convenio root, named by the operator pattern, and the document, fields and audit entry are stored in SQLite.

### Known limitations

- Block ingestion is CLI-first (`block ingest`) without an interactive review queue yet; filing applies the proposed fields directly. Scanned-image PDF pages are OCRed only from embedded images and only with the `ocr` feature configured.
- Scanned-page OCR needs the optional `ocr` build feature plus local model files (see above). With no `[ocr] model_dir` configured, scanned pages rely on operator input; a configured-but-unusable OCR setup errors instead of falling back silently. Born-digital PDFs propose fields from their text layer (`scan add --pdf`).
- Scanning requires an eSCL/AirScan scanner on the same LAN (or a configured device URL). TWAIN/WIA/SANE are not supported.
- No installer or portable bundle yet; build the binaries with Cargo.

## Privacy

This project is public. Real documents, personal data, CNPJ, values, names and screenshots must never be committed. Samples stay outside the repository. Tests use synthetic data generated at runtime.

The application does not send documents over the network; the only network endpoint is the scanner on the LAN. OCR models are local files supplied by the operator; they are never downloaded at runtime or committed.

## Documentation

- [Architecture](docs/architecture.md)
- [Document types](docs/document-types.md)
- [Privacy](docs/privacy.md)
- [Evaluation](docs/evaluation.md)
- [Status](docs/STATUS.md)

## Troubleshooting

- **Scanner not configured or not found**: run `agreemly doctor` to discover scanners on the LAN, or set the device URL in the workspace `config.toml` (`[scanner]`), `AGREEMLY_SCANNER_URL`, or `--device`.
- **Terminal shows broken characters**: use Windows Terminal or a UTF-8 terminal.
- **Workspace on a network drive**: move it to a local disk. SQLite is not reliable over network shares.

## Contributing

Found a bug or have an idea? Open an [issue](https://github.com/Leandro-74/Agreemly/issues) or send a pull request. Never attach real documents to an issue.

## License

This project is licensed under the MIT license. See the [LICENSE](LICENSE) file for details.
