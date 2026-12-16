//! Text-recognition engines behind a common interface.
//!
//! An engine turns scanned pages (or a PDF on disk) into recognized text
//! per page; [`crate::extract`] then proposes fields from that text. The
//! intake flow treats extracted values as proposals: the operator
//! confirms or edits them before anything is saved, so a weak engine can
//! never silently invent a critical value. The Rust PP-OCR engine wiring
//! (ONNX models, as used by the Python build) is a follow-up slice on
//! this branch; until then [`UnavailableOcr`] reports no text and the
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
    /// `user`, `ocr`, `text-layer` or another extractor identifier.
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

/// Recognized text of one page, produced by an [`OcrEngine`].
#[derive(Debug, Clone, PartialEq)]
pub struct RecognizedPage {
    /// 1-based page number inside the document.
    pub page_number: usize,
    pub text: String,
    /// Engine confidence for the page text (1.0 for a PDF text layer).
    pub confidence: f64,
    /// Engine identifier stored as the source of extracted fields.
    pub source: String,
}

/// Text-recognition engines implement this interface.
#[async_trait]
pub trait OcrEngine: Send + Sync {
    /// Recognizes text for the pages of one document.
    ///
    /// `pages` holds the scanned page images when the document comes
    /// from a scanner; it is empty when only `pdf_path` (an existing
    /// PDF file) is available, in which case implementations may read
    /// the PDF directly.
    async fn recognize(
        &self,
        pdf_path: &Path,
        pages: &[ScannedPage],
    ) -> Result<Vec<RecognizedPage>>;

    /// Short engine identifier stored with extracted fields.
    fn name(&self) -> &str;
}

/// Placeholder engine used until the ONNX OCR wiring lands.
pub struct UnavailableOcr;

#[async_trait]
impl OcrEngine for UnavailableOcr {
    async fn recognize(
        &self,
        _pdf_path: &Path,
        _pages: &[ScannedPage],
    ) -> Result<Vec<RecognizedPage>> {
        Ok(Vec::new())
    }

    fn name(&self) -> &str {
        "unavailable"
    }
}
