//! Headless engine for Agreemly (Rust rewrite, beta branch).
//!
//! This crate owns the catalog, the SQLite store, the physical convenio
//! folder filing and the scanning intake. It must not depend on terminal
//! UI or CLI code; interfaces reach it through these services.

pub mod block;
pub mod catalog;
pub mod classify;
pub mod error;
pub mod extract;
pub mod filing;
pub mod intake;
pub mod link;
pub mod ocr;
pub mod paths;
pub mod scan;
pub mod segment;
pub mod store;

pub use error::{CoreError, Result};
#[cfg(feature = "ocr")]
pub use ocr::PpOcrEngine;
pub use ocr::{FieldInput, OcrEngine, RecognizedPage, TextLayerOcr, UnavailableOcr};
pub use paths::{OcrConfig, Paths, ScannerConfig};
