//! Single-document intake: scan, extract, confirm, file, catalog.
//!
//! The operator picks the document type and confirms values; OCR only
//! proposes. User-confirmed values always win over extracted ones, beta
//! types and incomplete/invalid documents are filed but flagged for
//! review, mirroring the Python pipeline's precision policy.

use std::fs;
use std::path::PathBuf;

use chrono::Utc;

use crate::catalog::get_type;
use crate::filing::{document_dir, document_file_name, ensure_convenio_tree, unique_path};
use crate::ocr::{FieldInput, OcrEngine};
use crate::paths::Paths;
use crate::scan::{ScanOptions, ScannedPage, ScannerBackend};
use crate::store::Store;
use crate::{CoreError, Result};

pub const STATUS_APPROVED: &str = "aprovado";
pub const STATUS_REVIEW: &str = "revisar";

/// One manual "add document" operation.
#[derive(Debug, Clone)]
pub struct IntakeRequest {
    pub convenio_id: i64,
    /// Optional parcela (payment installment) label inside the convenio.
    pub parcela: Option<String>,
    pub doc_type: String,
    pub scan: ScanOptions,
    /// Values confirmed/edited by the operator; they override OCR output.
    pub user_fields: Vec<FieldInput>,
}

/// Outcome of a successful intake.
#[derive(Debug, Clone, PartialEq)]
pub struct IntakeResult {
    pub document_id: i64,
    pub file_path: PathBuf,
    pub status: String,
    pub fields: Vec<FieldInput>,
    pub missing_required: Vec<String>,
    pub invalid_fields: Vec<String>,
    pub page_count: usize,
}

/// Validates a CNPJ check-digit pair (fictitious-safe deterministic check).
pub fn cnpj_is_valid(value: &str) -> bool {
    let digits: Vec<u32> = value
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .map(|ch| ch.to_digit(10).expect("digit"))
        .collect();
    if digits.len() != 14 || digits.iter().all(|d| *d == digits[0]) {
        return false;
    }
    let check = |count: usize, start_weight: u32| -> u32 {
        let mut sum = 0_u32;
        let mut weight = start_weight;
        for digit in &digits[..count] {
            sum += digit * weight;
            weight = if weight == 2 { 9 } else { weight - 1 };
        }
        let remainder = sum % 11;
        if remainder < 2 { 0 } else { 11 - remainder }
    };
    check(12, 5) == digits[12] && check(13, 6) == digits[13]
}

fn merge_fields(extraction: Vec<FieldInput>, confirmed: Vec<FieldInput>) -> Vec<FieldInput> {
    let mut merged: Vec<FieldInput> = Vec::new();
    let apply = |incoming: FieldInput, merged: &mut Vec<FieldInput>| {
        if let Some(existing) = merged.iter_mut().find(|field| field.name == incoming.name) {
            *existing = incoming;
        } else {
            merged.push(incoming);
        }
    };
    for field in extraction {
        apply(field, &mut merged);
    }
    for field in confirmed {
        apply(field, &mut merged);
    }
    merged
}

fn assemble_pdf(pages: &[ScannedPage], dpi: u32) -> Result<Vec<u8>> {
    if pages.is_empty() {
        return Err(CoreError::EmptyScan);
    }
    if pages.len() == 1 && pages[0].content_type.to_ascii_lowercase().contains("pdf") {
        return Ok(pages[0].bytes.clone());
    }
    let mut pdf_pages = Vec::with_capacity(pages.len());
    for page in pages {
        let info = stepbrother_api::pdf::jpeg_info(&page.bytes)
            .map_err(|_| CoreError::UnsupportedPageFormat(page.content_type.clone()))?;
        pdf_pages.push(stepbrother_api::pdf::PdfPage {
            jpeg: &page.bytes,
            width: info.width,
            height: info.height,
            components: info.components,
        });
    }
    stepbrother_api::pdf::assemble_pdf(&pdf_pages, dpi)
        .map_err(|error| CoreError::PdfAssembly(error.to_string()))
}

/// Scans one document and files/catalogs it after confirmation.
///
/// `user_fields` are the operator-confirmed values (the CLI flags in the
/// MVP, the confirm/edit form in the TUI). The scanned source PDF is kept
/// under the workspace scan cache; the filed copy goes to the convenio
/// folder following the manual pattern.
pub async fn scan_and_save(
    paths: &Paths,
    store: &Store,
    scanner: &dyn ScannerBackend,
    ocr: &dyn OcrEngine,
    request: IntakeRequest,
) -> Result<IntakeResult> {
    let doc_type = get_type(&request.doc_type)
        .ok_or_else(|| CoreError::UnknownDocumentType(request.doc_type.clone()))?;
    let convenio = store
        .get_convenio(request.convenio_id)?
        .ok_or_else(|| CoreError::ConvenioNotFound(request.convenio_id.to_string()))?;

    let pages = scanner.scan(&request.scan).await?;
    let pdf_bytes = assemble_pdf(&pages, request.scan.dpi)?;
    let page_count = pages.len();

    let stamp = Utc::now().format("%Y%m%d%H%M%S").to_string();
    let scan_dir = paths
        .scans_dir()
        .join(format!("{stamp}-{}", std::process::id()));
    fs::create_dir_all(&scan_dir)?;
    let source_path = scan_dir.join("source.pdf");
    fs::write(&source_path, &pdf_bytes)?;

    let extraction = ocr.extract(&source_path, &pages).await?;
    let fields = merge_fields(extraction, request.user_fields);

    let missing_required: Vec<String> = doc_type
        .required_fields
        .iter()
        .filter(|name| {
            !fields
                .iter()
                .any(|field| field.name == **name && !field.value.trim().is_empty())
        })
        .map(|name| (*name).to_owned())
        .collect();
    let mut invalid_fields = Vec::new();
    if let Some(cnpj) = fields.iter().find(|field| field.name == "cnpj")
        && !cnpj_is_valid(&cnpj.value)
    {
        invalid_fields.push("cnpj".to_owned());
    }
    let status = if doc_type.beta || !missing_required.is_empty() || !invalid_fields.is_empty() {
        STATUS_REVIEW.to_owned()
    } else {
        STATUS_APPROVED.to_owned()
    };

    let convenio_folder = PathBuf::from(&convenio.folder_path);
    ensure_convenio_tree(&convenio_folder)?;
    let target_dir = document_dir(&convenio_folder, doc_type);
    fs::create_dir_all(&target_dir)?;
    let target = unique_path(&target_dir, &document_file_name(doc_type, &fields));
    let temp = target.with_file_name(format!(
        ".{}.tmp",
        target.file_name().expect("file name").to_string_lossy()
    ));
    fs::write(&temp, &pdf_bytes)?;
    fs::rename(&temp, &target)?;

    let payment_id = match request
        .parcela
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(parcela) => Some(store.find_or_create_payment(convenio.id, parcela)?),
        None => None,
    };
    let inserted = store.insert_document(
        convenio.id,
        payment_id,
        doc_type.id,
        &status,
        &target.to_string_lossy(),
        &fields,
    );
    let document_id = match inserted {
        Ok(id) => id,
        Err(error) => {
            let _ = fs::remove_file(&target);
            return Err(error);
        }
    };
    let _ = store.add_audit(
        "document",
        document_id,
        "scanned",
        &format!("pages={page_count} ocr={}", ocr.name()),
    );

    Ok(IntakeResult {
        document_id,
        file_path: target,
        status,
        fields,
        missing_required,
        invalid_fields,
        page_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filing::ensure_convenio_tree;
    use crate::scan::ScanSourceChoice;
    use async_trait::async_trait;
    use std::path::Path;

    fn minimal_jpeg(width: u16, height: u16, components: u8) -> Vec<u8> {
        let mut bytes = vec![
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, b'A', b'B', 0xFF, 0xC0, 0x00, 0x08, 8,
        ];
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.push(components);
        bytes
    }

    struct FakeScanner {
        pages: Vec<ScannedPage>,
    }

    #[async_trait]
    impl ScannerBackend for FakeScanner {
        async fn scan(&self, _options: &ScanOptions) -> crate::Result<Vec<ScannedPage>> {
            Ok(self.pages.clone())
        }
    }

    struct FakeOcr;

    #[async_trait]
    impl OcrEngine for FakeOcr {
        async fn extract(
            &self,
            _pdf_path: &Path,
            _pages: &[ScannedPage],
        ) -> crate::Result<Vec<FieldInput>> {
            // Fictitious synthetic values, generated for tests only.
            Ok(vec![
                FieldInput {
                    name: "numero".to_owned(),
                    value: "9999-9-2099".to_owned(),
                    source: "fake".to_owned(),
                    confidence: 0.9,
                },
                FieldInput {
                    name: "valor".to_owned(),
                    value: "9.999,99".to_owned(),
                    source: "fake".to_owned(),
                    confidence: 0.9,
                },
            ])
        }

        fn name(&self) -> &str {
            "fake"
        }
    }

    fn setup() -> (tempfile::TempDir, Paths, Store, i64) {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = Paths::with_roots(dir.path().join("ws"), dir.path().join("Convênios"));
        paths.ensure_workspace_dirs().expect("dirs");
        let store = Store::new(&paths.db_path());
        store.initialize().expect("init");
        let folder = paths.convenios_root.join("convenio-teste");
        ensure_convenio_tree(&folder).expect("tree");
        let convenio_id = store
            .upsert_convenio(
                "0001/2099",
                "outro",
                "",
                "convenio-teste",
                &folder.to_string_lossy(),
            )
            .expect("convenio");
        (dir, paths, store, convenio_id)
    }

    fn request(convenio_id: i64, user_fields: Vec<FieldInput>) -> IntakeRequest {
        IntakeRequest {
            convenio_id,
            parcela: None,
            doc_type: "nota_empenho".to_owned(),
            scan: ScanOptions {
                source: ScanSourceChoice::Adf,
                dpi: 200,
                color: "color".to_owned(),
                page_size: "a4".to_owned(),
            },
            user_fields,
        }
    }

    #[tokio::test]
    async fn scans_extracts_and_files_with_user_override() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![
                ScannedPage {
                    bytes: minimal_jpeg(100, 140, 3),
                    content_type: "image/jpeg".to_owned(),
                },
                ScannedPage {
                    bytes: minimal_jpeg(100, 140, 3),
                    content_type: "image/jpeg".to_owned(),
                },
            ],
        };
        let result = scan_and_save(
            &paths,
            &store,
            &scanner,
            &FakeOcr,
            request(
                convenio_id,
                vec![
                    FieldInput::user("data", "05/01/2099"),
                    FieldInput::user("numero", "0007-1-2099"),
                ],
            ),
        )
        .await
        .expect("intake");

        assert_eq!(result.status, STATUS_APPROVED);
        assert_eq!(result.page_count, 2);
        // User-confirmed numero wins over the OCR proposal.
        assert!(
            result
                .file_path
                .ends_with("Empenhos/0007-1-2099 - Nota de Empenho.pdf"),
            "{}",
            result.file_path.display()
        );
        assert!(result.file_path.is_file());
        let stored = store
            .get_document(result.document_id)
            .expect("get")
            .expect("document");
        assert_eq!(stored.fields.len(), 3);
        assert_eq!(stored.status, STATUS_APPROVED);
    }

    #[tokio::test]
    async fn missing_required_fields_still_file_for_review() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![ScannedPage {
                bytes: minimal_jpeg(100, 140, 1),
                content_type: "image/jpeg".to_owned(),
            }],
        };
        // No user valor/data; FakeOcr proposes numero+valor, so data stays missing.
        let result = scan_and_save(
            &paths,
            &store,
            &scanner,
            &FakeOcr,
            request(convenio_id, vec![]),
        )
        .await
        .expect("intake");
        assert_eq!(result.status, STATUS_REVIEW);
        assert_eq!(result.missing_required, vec!["data".to_owned()]);
        assert!(result.file_path.is_file());
    }

    #[test]
    fn cnpj_checksum_accepts_and_rejects() {
        // Fictitious base; check digits computed by the standard algorithm.
        fn with_check_digits(base: [u32; 12]) -> String {
            let mut digits = base.to_vec();
            for start_weight in [5_u32, 6] {
                let mut sum = 0_u32;
                let mut weight = start_weight;
                for digit in &digits {
                    sum += digit * weight;
                    weight = if weight == 2 { 9 } else { weight - 1 };
                }
                let remainder = sum % 11;
                digits.push(if remainder < 2 { 0 } else { 11 - remainder });
            }
            digits.iter().map(|d| d.to_string()).collect()
        }
        let valid = with_check_digits([0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5]);
        assert!(cnpj_is_valid(&valid), "{valid}");
        let mut tampered = valid.clone();
        let last = tampered.pop().expect("last");
        tampered.push(if last == '0' { '1' } else { '0' });
        assert!(!cnpj_is_valid(&tampered));
        assert!(!cnpj_is_valid("00000000000000"));
    }
}
