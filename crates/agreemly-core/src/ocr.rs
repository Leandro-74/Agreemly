//! Text-recognition engines behind a common interface.
//!
//! An engine turns scanned pages (or a PDF on disk) into recognized text
//! per page; [`crate::extract`] then proposes fields from that text. The
//! intake flow treats extracted values as proposals: the operator
//! confirms or edits them before anything is saved, so a weak engine can
//! never silently invent a critical value. Two engines exist:
//! [`TextLayerOcr`] for born-digital PDFs, and `PpOcrEngine` behind the
//! `ocr` feature for scanned page images (local PP-OCR models only,
//! never downloaded at runtime). [`UnavailableOcr`] reports no text.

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
    ///
    /// Implementations may perform CPU-heavy synchronous work (PDF
    /// parsing, ONNX inference); callers must invoke them from a
    /// blocking context (dedicated worker thread or `spawn_blocking`),
    /// never from a latency-sensitive async task.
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
        // pdf-extract can panic on malformed page/content objects;
        // containment turns that into a loud PdfText error instead of
        // aborting the CLI or killing the TUI worker thread.
        let texts = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pdf_extract::extract_text_by_pages(pdf_path)
        })) {
            Ok(Ok(texts)) => texts,
            Ok(Err(error)) => return Err(CoreError::PdfText(error.to_string())),
            Err(_) => {
                return Err(CoreError::PdfText(
                    "malformed PDF (text extraction failed)".to_owned(),
                ));
            }
        };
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

/// Detection model file expected inside an OCR `model_dir`.
#[cfg(feature = "ocr")]
pub const PPOCR_DET_MODEL: &str = "pp-ocrv6_small_det.onnx";
/// Recognition model file expected inside an OCR `model_dir`.
#[cfg(feature = "ocr")]
pub const PPOCR_REC_MODEL: &str = "pp-ocrv6_small_rec.onnx";
/// Character dictionary file expected inside an OCR `model_dir`.
#[cfg(feature = "ocr")]
pub const PPOCR_DICT: &str = "ppocrv6_dict.txt";

/// Portuguese administrative keywords that raise a page's quality
/// score; mirrors the Python RapidOCR rotation heuristic.
#[cfg(feature = "ocr")]
const OCR_KEYWORDS: &[&str] = &[
    "nota",
    "empenho",
    "liquidacao",
    "contrato",
    "medicao",
    "municipio",
    "prefeitura",
    "servico",
    "valor",
    "fornecimento",
    "despesa",
    "orcamentaria",
    "fiscal",
    "recibo",
    "pagamento",
    "convenio",
    "emenda",
    "parcela",
];

#[cfg(feature = "ocr")]
fn ocr_quality(text: &str, confidence: f64) -> f64 {
    let normalized = crate::extract::normalize(text);
    let hits = OCR_KEYWORDS
        .iter()
        .filter(|keyword| normalized.contains(**keyword))
        .count();
    normalized.chars().count() as f64 * (0.5 + confidence) + hits as f64 * 400.0
}

/// Pixel/side caps for OCR input images: far above a 600-DPI A4 page,
/// far below anything that could exhaust memory via clones/rotations.
#[cfg(feature = "ocr")]
const MAX_OCR_PIXELS: u64 = 50_000_000;
#[cfg(feature = "ocr")]
const MAX_OCR_SIDE: u32 = 20_000;

#[cfg(feature = "ocr")]
fn decode_rgb(bytes: &[u8]) -> Result<image::RgbImage> {
    use std::io::Cursor;
    // Header-only dimension probe first (a second reader decodes
    // below), so oversized images are rejected before allocation.
    let (width, height) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| CoreError::Ocr(format!("invalid image: {error}")))?
        .into_dimensions()
        .map_err(|error| CoreError::Ocr(format!("invalid image dimensions: {error}")))?;
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_OCR_SIDE || height > MAX_OCR_SIDE || pixels > MAX_OCR_PIXELS {
        return Err(CoreError::Ocr(format!(
            "image {width}x{height} exceeds OCR size limits"
        )));
    }
    let decoded = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| CoreError::Ocr(format!("invalid image: {error}")))?
        .decode()
        .map_err(|error| CoreError::Ocr(format!("invalid image: {error}")))?;
    Ok(decoded.to_rgb8())
}

#[cfg(feature = "ocr")]
fn rotate_rgb(img: &image::RgbImage, angle: u32) -> image::RgbImage {
    match angle {
        90 => image::imageops::rotate90(img),
        270 => image::imageops::rotate270(img),
        _ => image::imageops::rotate180(img),
    }
}

/// PP-OCR engine for scanned page images (feature `ocr`).
///
/// Models are local files inside one directory (see [`PPOCR_DET_MODEL`]
/// and friends); constructing the engine fails loudly when any file is
/// missing. Nothing is ever downloaded at runtime. Recognition runs
/// synchronously on the calling thread, mirroring the Python engine.
#[cfg(feature = "ocr")]
#[derive(Debug)]
pub struct PpOcrEngine {
    engine: oar_ocr::oarocr::OAROCR,
}

#[cfg(feature = "ocr")]
impl PpOcrEngine {
    /// Builds the pipeline from the local models in `model_dir`.
    pub fn new(model_dir: &Path) -> Result<Self> {
        let det = model_dir.join(PPOCR_DET_MODEL);
        let rec = model_dir.join(PPOCR_REC_MODEL);
        let dict = model_dir.join(PPOCR_DICT);
        let missing: Vec<String> = [
            (PPOCR_DET_MODEL, &det),
            (PPOCR_REC_MODEL, &rec),
            (PPOCR_DICT, &dict),
        ]
        .into_iter()
        .filter(|(_, path)| !path.is_file())
        .map(|(name, _)| name.to_owned())
        .collect();
        if !missing.is_empty() {
            return Err(CoreError::Ocr(format!(
                "missing OCR model files in {}: {}",
                model_dir.display(),
                missing.join(", ")
            )));
        }
        let engine = oar_ocr::oarocr::OAROCRBuilder::new(det, rec, dict)
            .build()
            .map_err(|error| CoreError::Ocr(error.to_string()))?;
        Ok(Self { engine })
    }

    fn predict_text(&self, img: &image::RgbImage) -> Result<(String, f64)> {
        // Inference errors are loud (configured-but-broken OCR must
        // never masquerade as blank pages); only a genuine
        // zero-region result is Ok(empty).
        let rows = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.engine.predict_with_rows(vec![img.clone()])
        }))
        .map_err(|_| CoreError::Ocr("OCR inference panicked".to_owned()))?
        .map_err(|error| CoreError::Ocr(error.to_string()))?;
        let Some(first) = rows.first() else {
            return Ok((String::new(), 0.0));
        };
        let text = first
            .page
            .text_by_rows(&first.row_ids)
            .map_err(|error| CoreError::Ocr(error.to_string()))?;
        let mut sum = 0.0_f64;
        let mut count = 0_u32;
        for region in first.page.recognized_text_regions() {
            if let Some(confidence) = region.confidence {
                sum += f64::from(confidence);
                count += 1;
            }
        }
        let confidence = if count > 0 {
            sum / f64::from(count)
        } else {
            0.0
        };
        Ok((text, confidence))
    }

    fn recognize_bytes(&self, bytes: &[u8]) -> Result<(String, f64)> {
        let base = decode_rgb(bytes)?;
        let mut best = self.predict_text(&base)?;
        let good_enough = best.1 >= 0.94 && best.0.trim().chars().count() >= 80;
        if !good_enough {
            for angle in [90, 270, 180] {
                let candidate = self.predict_text(&rotate_rgb(&base, angle))?;
                if ocr_quality(&candidate.0, candidate.1) > ocr_quality(&best.0, best.1) {
                    best = candidate;
                }
            }
        }
        Ok(best)
    }
}

#[cfg(feature = "ocr")]
#[async_trait]
impl OcrEngine for PpOcrEngine {
    async fn recognize(
        &self,
        _pdf_path: &Path,
        pages: &[ScannedPage],
    ) -> Result<Vec<RecognizedPage>> {
        let mut recognized = Vec::with_capacity(pages.len());
        for (index, page) in pages.iter().enumerate() {
            let (text, confidence) = self.recognize_bytes(&page.bytes)?;
            recognized.push(RecognizedPage {
                page_number: index + 1,
                text,
                confidence,
                source: "ppocr".to_owned(),
            });
        }
        Ok(recognized)
    }

    fn name(&self) -> &str {
        "ppocr"
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    /// Computes a fictitious formatted CNPJ from a 12-digit base
    /// (mirrors the Python test helper; values are generated at runtime
    /// and never appear as literals in the source tree).
    pub(crate) fn cnpj_from_base(base12: &str) -> String {
        let mut digits: Vec<u32> = base12.chars().filter_map(|ch| ch.to_digit(10)).collect();
        for weights in [
            vec![5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
            vec![6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2],
        ] {
            let total: u32 = digits
                .iter()
                .zip(weights.iter())
                .map(|(digit, weight)| digit * weight)
                .sum();
            let remainder = total % 11;
            digits.push(if remainder < 2 { 0 } else { 11 - remainder });
        }
        let joined: String = digits.iter().map(|d| d.to_string()).collect();
        crate::extract::format_cnpj(&joined)
    }

    /// Builds a minimal one-page PDF drawing each line with Helvetica.
    /// Test-only helper for synthetic fixtures.
    pub(crate) fn minimal_pdf(lines: &[&str]) -> Vec<u8> {
        minimal_pdf_pages(&[lines])
    }

    /// Builds a minimal multi-page PDF, one page per line slice.
    /// Test-only helper for synthetic fixtures.
    pub(crate) fn minimal_pdf_pages(pages: &[&[&str]]) -> Vec<u8> {
        let escape = |line: &str| {
            line.replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)")
        };
        let page_count = pages.len();
        // Object ids: 1 catalog, 2 pages, 3..=2+n page objects,
        // 3+n..=2+2n content streams, 3+2n font.
        let font_id = 3 + 2 * page_count;
        let kids = (0..page_count)
            .map(|index| format!("{} 0 R", 3 + index))
            .collect::<Vec<_>>()
            .join(" ");
        let mut objects: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>"),
        ];
        for index in 0..page_count {
            let content_id = 3 + page_count + index;
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Contents {content_id} 0 R \
                 /Resources << /Font << /F1 {font_id} 0 R >> >> >>"
            ));
        }
        for page_lines in pages {
            let mut content = String::new();
            for (index, line) in page_lines.iter().enumerate() {
                let y = 720 - i32::try_from(index).expect("line index") * 14;
                content.push_str(&format!(
                    "BT /F1 12 Tf 1 0 0 1 72 {y} Tm ({}) Tj ET\n",
                    escape(line)
                ));
            }
            objects.push(format!(
                "<< /Length {} >>\nstream\n{content}endstream",
                content.len()
            ));
        }
        objects.push(
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
             /Encoding /WinAnsiEncoding >>"
                .to_owned(),
        );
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

    #[tokio::test]
    async fn malformed_pdf_is_error_not_panic() {
        use lopdf::{Document, Object, dictionary};
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("malformed.pdf");
        let mut doc = Document::with_version("1.5");
        let catalog_id = doc.new_object_id();
        let pages_id = doc.new_object_id();
        let page_id = doc.new_object_id();
        let font_id = doc.new_object_id();
        let content_id = doc.new_object_id();
        doc.objects.insert(
            catalog_id,
            Object::Dictionary(
                dictionary! {"Type" => "Catalog", "Pages" => Object::Reference(pages_id)},
            ),
        );
        doc.objects.insert(
            pages_id,
            Object::Dictionary(
                dictionary! {"Type" => "Pages", "Kids" => vec![Object::Reference(page_id)], "Count" => 1},
            ),
        );
        // Deliberately malformed: no MediaBox, and a content stream
        // whose operators lack their operands.
        doc.objects.insert(
            page_id,
            Object::Dictionary(dictionary! {
                "Type" => "Page",
                "Parent" => Object::Reference(pages_id),
                "Contents" => Object::Reference(content_id),
                "Resources" => dictionary! {"Font" => dictionary! {"F1" => Object::Reference(font_id)}},
            }),
        );
        doc.objects.insert(
            content_id,
            Object::Stream(lopdf::Stream::new(
                dictionary! {},
                b"BT /F1 Tf (x) Tj ET".to_vec(),
            )),
        );
        doc.objects.insert(
            font_id,
            Object::Dictionary(
                dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"},
            ),
        );
        doc.trailer.set("Root", Object::Reference(catalog_id));
        let mut file = std::fs::File::create(&path).expect("create pdf");
        doc.save_to(&mut file).expect("save pdf");
        let error = TextLayerOcr
            .recognize(&path, &[])
            .await
            .expect_err("malformed pdf must be an error, not a panic");
        assert!(matches!(error, CoreError::PdfText(_)), "{error:?}");
    }

    #[cfg(feature = "ocr")]
    #[test]
    fn ocr_quality_rewards_long_keyword_text() {
        let plain = ocr_quality("xyz", 0.9);
        let rich = ocr_quality("NOTA DE EMPENHO\nVALOR DO CONVENIO", 0.5);
        assert!(rich > plain, "{rich} vs {plain}");
    }

    #[cfg(feature = "ocr")]
    #[test]
    fn ppocr_missing_models_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = PpOcrEngine::new(dir.path()).expect_err("missing models must fail");
        assert!(matches!(error, CoreError::Ocr(_)), "{error:?}");
        assert!(error.to_string().contains(PPOCR_DET_MODEL));
    }

    #[cfg(feature = "ocr")]
    #[test]
    fn decode_rgb_rejects_non_image_bytes() {
        assert!(decode_rgb(b"not an image").is_err());
    }

    /// Dev-only smoke test: needs local models (`AGREEMLY_TEST_OCR_MODELS`)
    /// and one scanned page image (`AGREEMLY_TEST_OCR_IMAGE`), both kept
    /// outside the repository. Run with:
    /// `cargo test --features ocr ppocr_smoke_with_local_models -- --ignored`
    #[cfg(feature = "ocr")]
    #[tokio::test]
    #[ignore = "requires local PP-OCR models and image via env vars"]
    async fn ppocr_smoke_with_local_models() {
        let models = std::env::var("AGREEMLY_TEST_OCR_MODELS").expect("models dir env var");
        let image = std::env::var("AGREEMLY_TEST_OCR_IMAGE").expect("image path env var");
        let engine = PpOcrEngine::new(Path::new(&models)).expect("engine from local models");
        let pages = vec![ScannedPage {
            bytes: std::fs::read(&image).expect("read test image"),
            content_type: "image/jpeg".to_owned(),
        }];
        let recognized = engine
            .recognize(Path::new("unused.pdf"), &pages)
            .await
            .expect("recognize");
        assert_eq!(recognized.len(), 1);
        assert_eq!(recognized[0].source, "ppocr");
        assert!((0.0..=1.0).contains(&recognized[0].confidence));
    }
}
