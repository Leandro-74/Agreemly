# Architecture

Agreemly is split into a headless core, a terminal interface and a command line. The core owns all document logic and can be tested without Textual.

## Layers

```text
src/agreemly/
├── cli.py              # Typer commands
├── config.py           # workspace, config.toml, paths
├── core/
│   ├── catalog/        # document types and page classification
│   ├── extract/        # field extraction and parsers
│   ├── ocr/            # local OCR engines
│   ├── store/          # SQLite, migrations, repositories
│   ├── export.py       # lossless PDF split and folder output
│   ├── link.py         # identifiers and document links
│   ├── pdf.py          # pypdfium2/pypdf wrappers
│   ├── pipeline.py     # end-to-end ingestion
│   ├── segment.py      # page grouping
│   └── validate.py     # deterministic validations
└── tui/                # Textual interface
```

The core must not import Textual or Typer. The TUI and CLI call the same services.

## Pipeline

1. **Ingest**: hash the source PDF, copy it to `originals/`, create a block and page rows.
2. **Text layer**: extract native text with pypdfium2. Pages with enough text skip OCR.
3. **OCR**: render scanned pages at the configured DPI and run RapidOCR locally. Results are cached by block hash, page, DPI and engine.
4. **Classification**: page signatures and weighted patterns produce a type and a confidence.
5. **Segmentation**: sequential pages are grouped into documents. Page numbering such as `Página 2 de 4` and table continuation patterns attach continuation pages.
6. **Extraction**: type-specific extractors read numbers, dates, values, CNPJ, process, contract and invoice identifiers.
7. **Validation**: check digits, sums, net values and required fields.
8. **Linking**: explicit identifiers first, then value/date heuristics with stored evidence.
9. **Review**: low confidence, beta types, missing fields and failed validations stay in the review queue.
10. **Export**: approved documents are split without re-rendering and written to the folder tree.

## Data model

SQLite is the source of truth. Main tables:

- `convenio`, `payment`
- `block`, `page`
- `document`, `document_page`
- `field`, `identifier`
- `link`, `validation`, `audit`
- `ocr_cache`
- `document_fts` (FTS5)

Every extracted field stores its page, confidence and extractor. The original PDF is immutable. Exported files are derived artifacts and can be regenerated.

## Confidence policy

- Auto-approval requires a confident type, required fields and passed validations.
- Beta document types always go to review until they are calibrated on real samples.
- Ambiguous links are proposed, not silently confirmed.
- A wrong critical value that was auto-approved is a release-blocking bug.

## OCR

RapidOCR with PP-OCR models is the default engine. It runs on ONNX Runtime, on CPU, with no network access. Model files are bundled in the portable Windows build. Tesseract is not a runtime dependency.

The OCR cache is keyed by block hash, page number, DPI and engine name. Re-ingesting the same block does not repeat OCR.

## Privacy boundary

The application does not send data over the network. There is no telemetry, remote logging or crash upload. Real samples stay outside the repository. Tests generate synthetic PDFs at runtime.
