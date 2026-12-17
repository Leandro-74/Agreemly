//! Single-document intake: scan, extract, confirm, file, catalog.
//!
//! The operator picks the document type and confirms values; OCR only
//! proposes. User-confirmed values always win over extracted ones, beta
//! types and incomplete/invalid documents are filed but flagged for
//! review, mirroring the Python pipeline's precision policy.

use std::fs;
use std::path::PathBuf;

use chrono::Utc;

use crate::catalog::{DocumentType, get_type};
pub use crate::extract::cnpj_is_valid;
use crate::extract::{extract_fields, nfe_key_is_valid, parse_brl, parse_date_iso};
use crate::filing::{document_dir, document_file_name, ensure_convenio_tree, unique_path};
use crate::ocr::{FieldInput, OcrEngine};
use crate::paths::Paths;
use crate::scan::{ScanOptions, ScannedPage, ScannerBackend};
use crate::store::{Convenio, Store};
use crate::{CoreError, Result};

pub const STATUS_APPROVED: &str = "aprovado";
pub const STATUS_REVIEW: &str = "revisar";

/// Minimum proposal (classification) confidence for auto-approval;
/// mirrors the Python review auto-approve threshold.
pub(crate) const AUTO_APPROVE_MIN_CONFIDENCE: f64 = 0.88;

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

pub(crate) fn ensure_type_and_convenio(
    store: &Store,
    doc_type: &str,
    convenio_id: i64,
) -> Result<(&'static DocumentType, Convenio)> {
    let doc_type =
        get_type(doc_type).ok_or_else(|| CoreError::UnknownDocumentType(doc_type.to_owned()))?;
    let convenio = store
        .get_convenio(convenio_id)?
        .ok_or_else(|| CoreError::ConvenioNotFound(convenio_id.to_string()))?;
    Ok((doc_type, convenio))
}

pub(crate) fn new_cache_source_path(paths: &Paths) -> Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let stamp = Utc::now().format("%Y%m%d%H%M%S").to_string();
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    let scan_dir = paths
        .scans_dir()
        .join(format!("{stamp}-{}-{sequence}-{nanos}", std::process::id()));
    fs::create_dir_all(&scan_dir)?;
    Ok(scan_dir.join("source.pdf"))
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

/// A scanned document waiting for operator confirmation; nothing is filed
/// or cataloged yet.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedScan {
    pub convenio_id: i64,
    pub parcela: Option<String>,
    pub doc_type: String,
    /// Scanned source PDF inside the workspace scan cache.
    pub source_path: PathBuf,
    pub page_count: usize,
    /// OCR proposals with the request's operator values merged on top.
    pub proposals: Vec<FieldInput>,
    /// Identifier of the OCR engine that produced the proposals.
    pub ocr_name: String,
    /// Proposal (classification) confidence gating auto-approval:
    /// 1.0 for operator-driven scan/PDF flows, the segment confidence
    /// for block segments.
    pub proposal_confidence: f64,
    /// Block page ids this document was segmented from (empty for
    /// single-document scan/PDF flows); persisted transactionally
    /// with the document row at confirm time.
    pub block_page_ids: Vec<i64>,
}

impl PreparedScan {
    /// Removes the cached source PDF when the operator abandons the scan.
    ///
    /// Only the source file and its (then empty) cache folder are removed.
    pub fn discard(&self) -> Result<()> {
        if self.source_path.is_file() {
            fs::remove_file(&self.source_path)?;
        }
        if let Some(dir) = self.source_path.parent() {
            let _ = fs::remove_dir(dir);
        }
        Ok(())
    }
}

/// Scans one document and extracts field proposals without filing it.
///
/// `request.user_fields` are merged over the OCR proposals, so values the
/// operator typed before scanning still win. Call [`confirm_scan`] with the
/// reviewed values to file and catalog the document.
pub async fn prepare_scan(
    paths: &Paths,
    store: &Store,
    scanner: &dyn ScannerBackend,
    ocr: &dyn OcrEngine,
    request: IntakeRequest,
) -> Result<PreparedScan> {
    ensure_type_and_convenio(store, &request.doc_type, request.convenio_id)?;

    let pages = scanner.scan(&request.scan).await?;
    let pdf_bytes = assemble_pdf(&pages, request.scan.dpi)?;
    let page_count = pages.len();

    let source_path = new_cache_source_path(paths)?;
    if let Err(error) = fs::write(&source_path, &pdf_bytes) {
        let _ = fs::remove_file(&source_path);
        if let Some(dir) = source_path.parent() {
            let _ = fs::remove_dir(dir);
        }
        return Err(error.into());
    }

    let recognized = match ocr.recognize(&source_path, &pages).await {
        Ok(recognized) => recognized,
        Err(error) => {
            let _ = fs::remove_file(&source_path);
            if let Some(dir) = source_path.parent() {
                let _ = fs::remove_dir(dir);
            }
            return Err(error);
        }
    };
    let extraction = extract_fields(&request.doc_type, &recognized);
    Ok(PreparedScan {
        convenio_id: request.convenio_id,
        parcela: request.parcela,
        doc_type: request.doc_type,
        source_path,
        page_count,
        proposals: merge_fields(extraction, request.user_fields),
        ocr_name: ocr.name().to_owned(),
        proposal_confidence: 1.0,
        block_page_ids: Vec::new(),
    })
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
    let prepared = prepare_scan(paths, store, scanner, ocr, request).await?;
    confirm_scan(store, &prepared, Vec::new())
}

/// One "add document from an existing PDF file" operation: the whole
/// file is the document, and its type is chosen by the operator.
#[derive(Debug, Clone)]
pub struct PdfIntakeRequest {
    pub convenio_id: i64,
    /// Optional parcela (payment installment) label inside the convenio.
    pub parcela: Option<String>,
    pub doc_type: String,
    /// Existing PDF file; it is copied into the scan cache and never
    /// modified in place.
    pub pdf_path: PathBuf,
    /// Values confirmed/edited by the operator; they override extracted
    /// proposals.
    pub user_fields: Vec<FieldInput>,
}

/// Copies an existing PDF into the scan cache and extracts field
/// proposals from it without filing anything.
///
/// `request.user_fields` are merged over the proposals, so values the
/// operator supplied up front still win. Call [`confirm_scan`] with the
/// reviewed values to file and catalog the document.
pub async fn prepare_pdf(
    paths: &Paths,
    store: &Store,
    ocr: &dyn OcrEngine,
    request: PdfIntakeRequest,
) -> Result<PreparedScan> {
    ensure_type_and_convenio(store, &request.doc_type, request.convenio_id)?;
    if !request.pdf_path.is_file() {
        return Err(CoreError::PdfText(format!(
            "pdf file not found: {}",
            request.pdf_path.display()
        )));
    }
    let source_path = new_cache_source_path(paths)?;
    if let Err(error) = fs::copy(&request.pdf_path, &source_path) {
        let _ = fs::remove_file(&source_path);
        if let Some(dir) = source_path.parent() {
            let _ = fs::remove_dir(dir);
        }
        return Err(error.into());
    }
    let recognized = match ocr.recognize(&source_path, &[]).await {
        Ok(recognized) => recognized,
        Err(error) => {
            let _ = fs::remove_file(&source_path);
            if let Some(dir) = source_path.parent() {
                let _ = fs::remove_dir(dir);
            }
            return Err(error);
        }
    };
    let extraction = extract_fields(&request.doc_type, &recognized);
    Ok(PreparedScan {
        convenio_id: request.convenio_id,
        parcela: request.parcela,
        doc_type: request.doc_type,
        page_count: recognized.len(),
        source_path,
        proposals: merge_fields(extraction, request.user_fields),
        ocr_name: ocr.name().to_owned(),
        proposal_confidence: 1.0,
        block_page_ids: Vec::new(),
    })
}

/// Ingests an existing PDF file and files/catalogs it after
/// confirmation, mirroring [`scan_and_save`] for scanned documents.
pub async fn save_pdf_document(
    paths: &Paths,
    store: &Store,
    ocr: &dyn OcrEngine,
    request: PdfIntakeRequest,
) -> Result<IntakeResult> {
    let prepared = prepare_pdf(paths, store, ocr, request).await?;
    confirm_scan(store, &prepared, Vec::new())
}

pub(crate) fn amount_cents(fields: &[FieldInput], name: &str) -> Option<i128> {
    let raw = fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.value.as_str())?;
    let normalized = parse_brl(raw)?;
    let (sign, body) = match normalized.strip_prefix('-') {
        Some(rest) => (-1_i128, rest),
        None => (1_i128, normalized.as_str()),
    };
    let (units, frac) = body.split_once('.')?;
    let cents = units
        .parse::<i128>()
        .ok()?
        .checked_mul(100)?
        .checked_add(frac.parse::<i128>().ok()?)?;
    Some(sign * cents)
}

/// Deterministic field validations shared by scan/PDF/block intake:
/// CNPJ check digits (every `cnpj*` field), NFe access-key check
/// digits, liquidation arithmetic (net = gross - retained > 0),
/// date/currency shape (real dates, non-negative amounts), and a
/// minimum-confidence gate for non-operator fields.
/// Returns the offending field names, deduplicated.
pub(crate) fn invalid_fields(fields: &[FieldInput]) -> Vec<String> {
    let mut invalid: Vec<String> = Vec::new();
    let push = |name: &str, invalid: &mut Vec<String>| {
        if !invalid.iter().any(|existing| existing == name) {
            invalid.push(name.to_owned());
        }
    };
    for name in [
        "cnpj",
        "cnpj_emitente",
        "cnpj_destinatario",
        "cnpj_prestador",
        "cnpj_tomador",
    ] {
        if let Some(field) = fields.iter().find(|field| field.name == name)
            && !cnpj_is_valid(&field.value)
        {
            push(name, &mut invalid);
        }
    }
    if let Some(chave) = fields.iter().find(|field| field.name == "chave_acesso")
        && !nfe_key_is_valid(&chave.value)
    {
        push("chave_acesso", &mut invalid);
    }
    let gross = amount_cents(fields, "valor_liquidado");
    let retained = amount_cents(fields, "valor_retido");
    let net = amount_cents(fields, "valor_liquido");
    if let (Some(gross), Some(retained), Some(net)) = (gross, retained, net)
        && (gross - retained - net).abs() > 2
    {
        push("valor_liquido", &mut invalid);
    }
    if net.is_some_and(|net| net <= 0) {
        push("valor_liquido", &mut invalid);
    }
    // Date/currency shape validation (Python `validate_document`
    // parity): date fields must parse to a real calendar date in
    // 1900..=2200 (BR input formats are accepted, matching operator
    // entry); currency fields must parse and be >= 0.
    for name in ["data", "data_emissao", "data_vencimento", "data_abertura"] {
        if let Some(field) = fields.iter().find(|field| field.name == name)
            && !date_value_valid(&field.value)
        {
            push(name, &mut invalid);
        }
    }
    for name in [
        "valor",
        "valor_liquido",
        "valor_liquidado",
        "valor_retido",
        "valor_total",
        "valor_empenho",
        "saldo",
        "retencao_inss",
        "retencao_irrf",
        "retencao_iss",
    ] {
        if fields.iter().any(|field| field.name == name)
            && !amount_cents(fields, name).is_some_and(|cents| cents >= 0)
        {
            push(name, &mut invalid);
        }
    }
    // Unparseable extractor fallbacks carry confidence 0.4; a
    // non-operator field that weak must never auto-approve.
    for field in fields {
        if field.source != "user" && field.confidence < 0.7 {
            push(&field.name, &mut invalid);
        }
    }
    invalid
}

fn date_value_valid(value: &str) -> bool {
    let Some(iso) = parse_date_iso(value) else {
        return false;
    };
    let Some(year) = iso
        .split('-')
        .next()
        .and_then(|part| part.parse::<i32>().ok())
    else {
        return false;
    };
    (1900..=2200).contains(&year)
}

/// Files and catalogs a prepared scan with the operator's reviewed values.
///
/// `edits` override the prepared proposals by field name; validation and
/// the approval status are computed on the merged result.
pub fn confirm_scan(
    store: &Store,
    prepared: &PreparedScan,
    edits: Vec<FieldInput>,
) -> Result<IntakeResult> {
    let (doc_type, convenio) =
        ensure_type_and_convenio(store, &prepared.doc_type, prepared.convenio_id)?;
    let pdf_bytes = fs::read(&prepared.source_path)?;
    let page_count = prepared.page_count;
    let fields = merge_fields(prepared.proposals.clone(), edits);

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
    let invalid_fields = invalid_fields(&fields);
    let status = if doc_type.beta
        || !missing_required.is_empty()
        || !invalid_fields.is_empty()
        || prepared.proposal_confidence < AUTO_APPROVE_MIN_CONFIDENCE
    {
        STATUS_REVIEW.to_owned()
    } else {
        STATUS_APPROVED.to_owned()
    };

    // Resolve the payment before touching the filesystem so a DB
    // failure cannot orphan a filed PDF.
    let payment_id = match prepared
        .parcela
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(parcela) => Some(store.find_or_create_payment(convenio.id, parcela)?),
        None => None,
    };

    let convenio_folder = PathBuf::from(&convenio.folder_path);
    ensure_convenio_tree(&convenio_folder)?;
    let target_dir = document_dir(&convenio_folder, doc_type);
    fs::create_dir_all(&target_dir)?;
    let target = unique_path(&target_dir, &document_file_name(doc_type, &fields))?;
    let temp = target.with_file_name(format!(
        ".{}.tmp",
        target.file_name().expect("file name").to_string_lossy()
    ));
    if let Err(error) = fs::write(&temp, &pdf_bytes) {
        let _ = fs::remove_file(&temp);
        let _ = fs::remove_file(&target);
        return Err(error.into());
    }
    if let Err(error) = fs::rename(&temp, &target) {
        let _ = fs::remove_file(&temp);
        let _ = fs::remove_file(&target);
        return Err(error.into());
    }
    let inserted = store.insert_document_with_pages(
        convenio.id,
        payment_id,
        doc_type.id,
        &status,
        &target.to_string_lossy(),
        &fields,
        &prepared.block_page_ids,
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
        &format!("pages={page_count} ocr={}", prepared.ocr_name),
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
        async fn recognize(
            &self,
            _pdf_path: &Path,
            _pages: &[ScannedPage],
        ) -> crate::Result<Vec<crate::ocr::RecognizedPage>> {
            // Fictitious synthetic page text, generated for tests only.
            Ok(vec![crate::ocr::RecognizedPage {
                page_number: 1,
                text: "NOTA DE EMPENHO\n9999-9/2099\nVALOR DESTE EMPENHO:\n9.999,99\n".to_owned(),
                confidence: 1.0,
                source: "fake".to_owned(),
            }])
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

    #[tokio::test]
    async fn prepare_does_not_file_and_confirm_applies_edits() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![ScannedPage {
                bytes: minimal_jpeg(100, 140, 3),
                content_type: "image/jpeg".to_owned(),
            }],
        };
        let prepared = prepare_scan(
            &paths,
            &store,
            &scanner,
            &FakeOcr,
            request(convenio_id, vec![FieldInput::user("data", "05/01/2099")]),
        )
        .await
        .expect("prepare");

        assert!(prepared.source_path.is_file());
        assert_eq!(prepared.page_count, 1);
        assert_eq!(prepared.ocr_name, "fake");
        // OCR proposals plus the operator value merged on top.
        let names: Vec<&str> = prepared.proposals.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["numero", "valor", "data"]);
        let empenhos = paths.convenios_root.join("convenio-teste").join("Empenhos");
        let filed_before = fs::read_dir(&empenhos).expect("dir").count();
        assert_eq!(filed_before, 0, "nothing is filed before confirmation");

        let result = confirm_scan(
            &store,
            &prepared,
            vec![FieldInput::user("numero", "0007-1-2099")],
        )
        .expect("confirm");
        assert_eq!(result.status, STATUS_APPROVED);
        assert!(
            result
                .file_path
                .ends_with("Empenhos/0007-1-2099 - Nota de Empenho.pdf")
        );
        let numero = result
            .fields
            .iter()
            .find(|f| f.name == "numero")
            .expect("numero");
        assert_eq!(numero.source, "user");
    }

    #[tokio::test]
    async fn discard_removes_cached_scan() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![ScannedPage {
                bytes: minimal_jpeg(100, 140, 1),
                content_type: "image/jpeg".to_owned(),
            }],
        };
        let prepared = prepare_scan(
            &paths,
            &store,
            &scanner,
            &FakeOcr,
            request(convenio_id, vec![]),
        )
        .await
        .expect("prepare");
        let cache_dir = prepared.source_path.parent().expect("dir").to_path_buf();
        prepared.discard().expect("discard");
        assert!(!prepared.source_path.exists());
        assert!(!cache_dir.exists());
    }

    #[tokio::test]
    async fn pdf_text_layer_prepare_and_confirm_files_document() {
        let (dir, paths, store, convenio_id) = setup();
        // Fictitious synthetic PDF, built in-test; original stays untouched.
        let bytes = crate::ocr::test_support::minimal_pdf(&[
            "NOTA DE EMPENHO",
            "100-1/2026",
            "Data de Emissao: 05/01/2026",
            "VALOR DESTE EMPENHO:",
            "1.000,00",
        ]);
        let input = dir.path().join("input.pdf");
        fs::write(&input, &bytes).expect("write input pdf");

        let prepared = prepare_pdf(
            &paths,
            &store,
            &crate::ocr::TextLayerOcr,
            PdfIntakeRequest {
                convenio_id,
                parcela: None,
                doc_type: "nota_empenho".to_owned(),
                pdf_path: input.clone(),
                user_fields: Vec::new(),
            },
        )
        .await
        .expect("prepare pdf");
        assert_eq!(prepared.page_count, 1);
        assert_eq!(prepared.ocr_name, "text-layer");
        assert_ne!(prepared.source_path, input);
        assert_eq!(fs::read(&input).expect("read input"), bytes);
        let found = |name: &str| {
            prepared
                .proposals
                .iter()
                .find(|field| field.name == name)
                .map(|field| field.value.as_str())
        };
        assert_eq!(found("numero"), Some("100-1/2026"));
        assert_eq!(found("data"), Some("2026-01-05"));
        assert_eq!(found("valor"), Some("1000.00"));

        let result = confirm_scan(
            &store,
            &prepared,
            vec![FieldInput::user("numero", "0007-1-2099")],
        )
        .expect("confirm pdf");
        assert_eq!(result.status, STATUS_APPROVED);
        assert!(
            result
                .file_path
                .ends_with("Empenhos/0007-1-2099 - Nota de Empenho.pdf"),
            "{}",
            result.file_path.display()
        );
        assert!(result.file_path.is_file());
    }

    #[tokio::test]
    async fn pdf_missing_file_is_an_error() {
        let (dir, paths, store, convenio_id) = setup();
        let error = prepare_pdf(
            &paths,
            &store,
            &crate::ocr::TextLayerOcr,
            PdfIntakeRequest {
                convenio_id,
                parcela: None,
                doc_type: "nota_empenho".to_owned(),
                pdf_path: dir.path().join("missing.pdf"),
                user_fields: Vec::new(),
            },
        )
        .await
        .expect_err("missing pdf must fail");
        assert!(matches!(error, CoreError::PdfText(_)), "{error:?}");
    }

    #[tokio::test]
    async fn liquidation_net_mismatch_goes_to_review() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![ScannedPage {
                bytes: minimal_jpeg(100, 140, 1),
                content_type: "image/jpeg".to_owned(),
            }],
        };
        let mut fields = request(
            convenio_id,
            vec![
                FieldInput::user("numero", "1234/2099"),
                FieldInput::user("data", "05/01/2099"),
                FieldInput::user("empenho", "100-1/2099"),
                FieldInput::user("valor_liquido", "80.00"),
                FieldInput::user("valor_liquidado", "100.00"),
                FieldInput::user("valor_retido", "10.00"),
            ],
        );
        fields.doc_type = "nota_liquidacao".to_owned();
        let result = scan_and_save(&paths, &store, &scanner, &FakeOcr, fields)
            .await
            .expect("intake");
        assert_eq!(result.status, STATUS_REVIEW);
        assert!(
            result
                .invalid_fields
                .iter()
                .any(|name| name == "valor_liquido"),
            "{:?}",
            result.invalid_fields
        );
        assert!(result.file_path.is_file());
    }

    #[tokio::test]
    async fn low_proposal_confidence_stays_in_review() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![ScannedPage {
                bytes: minimal_jpeg(100, 140, 1),
                content_type: "image/jpeg".to_owned(),
            }],
        };
        let mut prepared = prepare_scan(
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
        .expect("prepare");
        prepared.proposal_confidence = 0.45;
        let result = confirm_scan(&store, &prepared, Vec::new()).expect("confirm");
        assert_eq!(result.status, STATUS_REVIEW);
        assert!(result.missing_required.is_empty());
        assert!(result.invalid_fields.is_empty());
    }

    #[tokio::test]
    async fn invalid_date_and_negative_currency_go_to_review() {
        let (_dir, paths, store, convenio_id) = setup();
        let scanner = FakeScanner {
            pages: vec![ScannedPage {
                bytes: minimal_jpeg(100, 140, 1),
                content_type: "image/jpeg".to_owned(),
            }],
        };
        let result = scan_and_save(
            &paths,
            &store,
            &scanner,
            &FakeOcr,
            request(
                convenio_id,
                vec![
                    FieldInput::user("data", "31/02/2099"),
                    FieldInput::user("valor", "-10,00"),
                ],
            ),
        )
        .await
        .expect("intake");
        assert_eq!(result.status, STATUS_REVIEW);
        assert!(
            result.invalid_fields.iter().any(|name| name == "data"),
            "{:?}",
            result.invalid_fields
        );
        assert!(
            result.invalid_fields.iter().any(|name| name == "valor"),
            "{:?}",
            result.invalid_fields
        );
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
