# Third-party notices

Agreemly is distributed under the MIT license. The main runtime dependencies and their licenses are listed below. This file is a summary, not a replacement for the license texts shipped by each project.

| Component | License | Use |
| --- | --- | --- |
| Textual | MIT | Terminal interface |
| Typer | MIT | Command line |
| Pydantic | MIT | Data validation |
| pypdfium2 | Apache-2.0 OR BSD-3-Clause | PDF rendering and text extraction |
| PDFium | BSD-3-Clause | PDF engine used by pypdfium2 |
| pypdf | BSD-3-Clause | PDF page splitting |
| RapidOCR | Apache-2.0 | Local OCR pipeline |
| ONNX Runtime | MIT | Local OCR inference |
| PP-OCR models | Apache-2.0 | OCR detection and recognition |
| Pillow | HPND | Image handling |
| NumPy | BSD-3-Clause | Array handling |
| platformdirs | MIT | Default workspace paths |
| tomli-w | MIT | Configuration writing |

Development and build tools:

| Component | License | Use |
| --- | --- | --- |
| pytest | MIT | Tests |
| pytest-asyncio | Apache-2.0 | Async tests |
| Ruff | MIT | Linting and formatting |
| mypy | MIT | Type checking |
| ReportLab | BSD-3-Clause | Synthetic test PDFs |
| PyInstaller | GPL-2.0 with bootloader exception | Windows packaging |

The OCR model files are downloaded during development or build, verified by checksum and bundled with the portable distribution. They are not committed to this repository.
