//! OCR extraction behind a common interface.
//!
//! The intake flow treats extracted values as proposals: the operator
//! confirms or edits them before anything is saved, so a weak engine can
//! never silently invent a critical value. The Rust OCR engine wiring
//! (ONNX PP-OCR models, as used by the Python build) is a follow-up slice
//! on this branch; until then [`UnavailableOcr`] reports no fields and the
//! confirmed operator input is what gets filed.

use std::path::Path;

use async_trait::async_trait;

use crate::Result;
use crate::scan::ScannedPage;

/// One field value proposed for a document, with its provenance.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldInput {
    pub name: String,
    pub value: String,
    /// `user`, `ocr` or another extractor identifier.
    pub source: String,
    pub confidence: f64,
}

impl FieldInput {
    /// A value typed/confirmed by the operator (authoritative).
    pub fn user(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            source: "user".to_owned(),
            confidence: 1.0,
        }
    }
}

/// OCR engines implement this interface over scanned pages.
#[async_trait]
pub trait OcrEngine: Send + Sync {
    /// Proposes field values for the scanned pages of one document.
    async fn extract(&self, pdf_path: &Path, pages: &[ScannedPage]) -> Result<Vec<FieldInput>>;

    /// Short engine identifier stored with extracted fields.
    fn name(&self) -> &str;
}

/// Placeholder engine used until the ONNX OCR wiring lands.
pub struct UnavailableOcr;

#[async_trait]
impl OcrEngine for UnavailableOcr {
    async fn extract(&self, _pdf_path: &Path, _pages: &[ScannedPage]) -> Result<Vec<FieldInput>> {
        Ok(Vec::new())
    }

    fn name(&self) -> &str {
        "unavailable"
    }
}
