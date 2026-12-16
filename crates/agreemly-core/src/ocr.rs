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

use crate::scan::ScannedPage;
use crate::{CoreError, Result};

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

/// Minimum non-whitespace characters for a page's text layer to count
/// as recognized text (mirrors the Python `min_text_chars` default).
pub const MIN_TEXT_CHARS: usize = 40;

/// Engine that reads the embedded text layer of a PDF file.
///
/// One [`RecognizedPage`] is returned per PDF page: pages whose text
/// layer holds at least [`MIN_TEXT_CHARS`] non-whitespace characters
/// come back verbatim at confidence 1.0; thinner pages (typically
/// scanned images) come back empty so no field is guessed from them.
/// The scanned-page images are ignored; this engine is for documents
/// that already exist as PDF files.
pub struct TextLayerOcr;

#[async_trait]
impl OcrEngine for TextLayerOcr {
    async fn recognize(
        &self,
        pdf_path: &Path,
        _pages: &[ScannedPage],
    ) -> Result<Vec<RecognizedPage>> {
        let texts = pdf_extract::extract_text_by_pages(pdf_path)
            .map_err(|error| CoreError::PdfText(error.to_string()))?;
        Ok(texts
            .into_iter()
            .enumerate()
            .map(|(index, text)| {
                let chars = text.chars().filter(|ch| !ch.is_whitespace()).count();
                if chars >= MIN_TEXT_CHARS {
                    RecognizedPage {
                        page_number: index + 1,
                        text,
                        confidence: 1.0,
                        source: "text-layer".to_owned(),
                    }
                } else {
                    RecognizedPage {
                        page_number: index + 1,
                        text: String::new(),
                        confidence: 0.0,
                        source: "text-layer".to_owned(),
                    }
                }
            })
            .collect())
    }

    fn name(&self) -> &str {
        "text-layer"
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    /// Builds a minimal one-page PDF drawing each line with Helvetica.
    /// Test-only helper for synthetic fixtures.
    pub(crate) fn minimal_pdf(lines: &[&str]) -> Vec<u8> {
        let escape = |line: &str| {
            line.replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)")
        };
        let mut content = String::new();
        for (index, line) in lines.iter().enumerate() {
            let y = 720 - i32::try_from(index).expect("line index") * 14;
            content.push_str(&format!(
                "BT /F1 12 Tf 1 0 0 1 72 {y} Tm ({}) Tj ET\n",
                escape(line)
            ));
        }
        let objects: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}endstream",
                content.len()
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
             /Encoding /WinAnsiEncoding >>"
                .to_owned(),
        ];
        let mut pdf = Vec::from(&b"%PDF-1.4\n"[..]);
        let mut offsets = Vec::new();
        for (index, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
        }
        let xref_start = pdf.len();
        let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for offset in offsets {
            xref.push_str(&format!("{offset:010} 00000 n \n"));
        }
        pdf.extend_from_slice(xref.as_bytes());
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::test_support::minimal_pdf;

    #[tokio::test]
    async fn text_layer_reads_page_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("doc.pdf");
        std::fs::write(
            &path,
            minimal_pdf(&[
                "NOTA DE EMPENHO",
                "100-1/2026",
                "Data de Emissao: 05/01/2026",
                "VALOR DESTE EMPENHO:",
                "1.000,00",
            ]),
        )
        .expect("write pdf");
        let pages = TextLayerOcr.recognize(&path, &[]).await.expect("recognize");
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].page_number, 1);
        assert_eq!(pages[0].confidence, 1.0);
        assert_eq!(pages[0].source, "text-layer");
        assert!(
            pages[0].text.contains("NOTA DE EMPENHO"),
            "{}",
            pages[0].text
        );
        assert!(pages[0].text.contains("100-1/2026"), "{}", pages[0].text);
    }

    #[tokio::test]
    async fn thin_text_layer_yields_no_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("thin.pdf");
        std::fs::write(&path, minimal_pdf(&["hi"])).expect("write pdf");
        let pages = TextLayerOcr.recognize(&path, &[]).await.expect("recognize");
        assert_eq!(pages.len(), 1);
        assert!(pages[0].text.is_empty());
        assert_eq!(pages[0].confidence, 0.0);
    }

    #[tokio::test]
    async fn missing_pdf_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("missing.pdf");
        let error = TextLayerOcr
            .recognize(&path, &[])
            .await
            .expect_err("missing pdf must fail");
        assert!(matches!(error, CoreError::PdfText(_)), "{error:?}");
    }
}
