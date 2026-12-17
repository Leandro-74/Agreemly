# Third-party notices

Agreemly is distributed under the MIT license. The main Rust runtime dependencies and their licenses are listed below. This file is a summary, not a replacement for the license texts shipped by each project.

| Component | License | Use |
| --- | --- | --- |
| StepBrother crates (`stepbrother-core`, `stepbrother-escl`, `stepbrother-api`) | MIT OR Apache-2.0 | eSCL/AirScan scanning and PDF assembly, consumed by Git tag `v0.1.1` |
| SQLite (bundled by `rusqlite`) | Public domain | Catalog storage |
| `rusqlite` | MIT | SQLite binding |
| `pdf-extract` (over `lopdf`) | MIT | PDF text-layer extraction |
| `oar-ocr`/`ort` (over ONNX Runtime), only with the `ocr` feature | Apache-2.0 (`oar-ocr`), MIT OR Apache-2.0 (`ort`), MIT (ONNX Runtime) | Scanned-page PP-OCR |
| `sha2` | MIT OR Apache-2.0 | Content hashing of block originals |
| `image`, only with the `ocr` feature | MIT OR Apache-2.0 | Decoding scanned page images for OCR |
| `tokio` | MIT | Async runtime |
| `serde`, `toml`, `chrono`, `directories` | MIT OR Apache-2.0 | Configuration and data plumbing |
| `clap` | MIT OR Apache-2.0 | Command line parsing |
| `ratatui`, `crossterm` | MIT | Terminal interface |
| `anyhow`, `thiserror`, `async-trait`, `futures-util` | MIT OR Apache-2.0 | Errors and async utilities |

Development and build tools:

| Component | License | Use |
| --- | --- | --- |
| Rust stable toolchain, `rustfmt`, `clippy` | MIT OR Apache-2.0 | Build, format and lint |
| `tempfile` | MIT OR Apache-2.0 | Tests |

OCR model files are not bundled or committed. With the `ocr` feature enabled, PP-OCRv6 models are local files supplied by the operator (see `[ocr] model_dir` in the docs) and never downloaded at runtime; the engine does not verify checksums — it checks that the expected files exist and fails when they cannot be loaded.
