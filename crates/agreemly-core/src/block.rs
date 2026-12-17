//! Payment-block ingestion: classify, segment, split, file, link.
//!
//! Ported from the Python pipeline on `main` (`core/pipeline.py`,
//! `core/segment.py`, `core/link.py`), adapted to the Rust beta flow.
//! `prepare_block` recognizes every page (embedded text layer first,
//! OCR over embedded page images for thin pages when an engine is
//! supplied), classifies and segments pages into document proposals,
//! extracts fields and computes deterministic links — without filing
//! anything. `confirm_block` then splits the original PDF by page
//! range (original page content preserved), files each segment
//! through the same `confirm_scan` path as single scans, and persists
//! the links. The original PDF is copied into the workspace cache by
//! content hash and never modified; re-preparing a processed hash
//! reuses the stored pages.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use lopdf::{Document, Object};
use sha2::{Digest, Sha256};

use crate::catalog::get_type;
use crate::classify::{PageClassification, classify_page};
use crate::extract::{extract_fields, nfe_key_digits};
use crate::intake::{
    AUTO_APPROVE_MIN_CONFIDENCE, PreparedScan, STATUS_REVIEW, confirm_scan,
    ensure_type_and_convenio, invalid_fields,
};
use crate::link::{LinkDocument, LinkProposal, build_links};
use crate::ocr::{FieldInput, OcrEngine, RecognizedPage, TextLayerOcr};
use crate::paths::Paths;
use crate::scan::ScannedPage;
use crate::segment::{DocumentProposal as SegmentProposal, SegmentPage, segment_pages};
use crate::store::{Store, StoredPage};
use crate::{CoreError, Result};

/// One segmented document of a prepared block, with proposed fields.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockProposal {
    pub type_id: String,
    pub page_numbers: Vec<usize>,
    pub confidence: f64,
    /// `aprovado` requires a stable type, confidence >= 0.88, all
    /// required fields present and no failed deterministic validation.
    pub status: String,
    pub fields: Vec<FieldInput>,
    pub missing_required: Vec<String>,
    pub invalid_fields: Vec<String>,
}

/// A block ready for operator review; nothing is filed yet.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedBlock {
    pub block_id: i64,
    pub sha256: String,
    /// Cached original PDF (`cache/originals/<sha256>.pdf`).
    pub original_path: PathBuf,
    pub page_count: usize,
    pub proposals: Vec<BlockProposal>,
    pub links: Vec<LinkProposal>,
    /// Engines that produced the page texts, joined by `+`.
    pub engine_name: String,
}

/// Copies the source PDF into the originals cache atomically
/// (temp sibling + rename), so a failed copy never leaves a truncated
/// original that later prepares would mistake for the real file.
fn copy_original(pdf_path: &Path, original_path: &Path) -> Result<()> {
    // A cached original whose size disagrees with the source is a
    // truncated leftover from an older build: recopy over it.
    let source_len = fs::metadata(pdf_path).map(|meta| meta.len());
    if original_path.is_file()
        && source_len
            .ok()
            .is_some_and(|len| fs::metadata(original_path).is_ok_and(|meta| meta.len() == len))
    {
        return Ok(());
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = original_path.with_extension(format!("tmp-{}-{sequence}", std::process::id()));
    let copied = fs::copy(pdf_path, &tmp_path).and_then(|_| fs::rename(&tmp_path, original_path));
    match copied {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&tmp_path);
            Err(error.into())
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn non_ws_chars(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

fn pdf_error(error: impl std::fmt::Display) -> CoreError {
    CoreError::PdfText(error.to_string())
}

/// Splits one document's pages out of a PDF, preserving the original
/// page content (pages are removed from a loaded copy; nothing is
/// re-rendered).
pub fn split_pdf_pages(pdf_path: &Path, page_numbers: &[usize]) -> Result<Vec<u8>> {
    if page_numbers.is_empty() {
        return Err(CoreError::PdfText("no pages selected".to_owned()));
    }
    let bytes = fs::read(pdf_path)?;
    let mut doc = Document::load_mem(&bytes).map_err(pdf_error)?;
    let pages = doc.get_pages();
    let total = u32::try_from(pages.len()).unwrap_or(u32::MAX);
    let keep: BTreeSet<u32> = page_numbers
        .iter()
        .map(|number| u32::try_from(*number).unwrap_or(u32::MAX))
        .collect();
    if keep.len() != page_numbers.len() {
        return Err(CoreError::PdfText(
            "duplicate page numbers in split request".to_owned(),
        ));
    }
    if keep.iter().any(|number| *number == 0 || *number > total) {
        return Err(CoreError::PdfText(format!(
            "page range out of bounds (document has {total} pages)"
        )));
    }
    let delete: Vec<u32> = (1..=total)
        .filter(|number| !keep.contains(number))
        .collect();
    doc.delete_pages(&delete);
    doc.prune_objects();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(pdf_error)?;
    Ok(out)
}

fn resolve<'a>(doc: &'a Document, mut obj: &'a Object) -> &'a Object {
    // Bounded dereference: cyclic references in a crafted PDF must
    // never hang the process.
    for _ in 0..10 {
        match obj {
            Object::Reference(id) => match doc.get_object(*id) {
                Ok(next) => obj = next,
                Err(_) => return obj,
            },
            _ => return obj,
        }
    }
    obj
}

fn is_jpeg_image(stream: &lopdf::Stream) -> bool {
    let subtype = stream
        .dict
        .get(b"Subtype")
        .and_then(Object::as_name)
        .unwrap_or(b"");
    if subtype != b"Image" {
        return false;
    }
    match stream.dict.get(b"Filter") {
        Ok(filter) => match filter {
            Object::Name(name) => name == b"DCTDecode",
            Object::Array(items) => items
                .iter()
                .any(|item| item.as_name().is_ok_and(|name| name == b"DCTDecode")),
            _ => false,
        },
        Err(_) => false,
    }
}

/// Extracts the embedded JPEG images of one PDF page (the usual form
/// of scanned pages), walking inherited page resources.
fn embedded_page_images(pdf_bytes: &[u8], page_number: usize) -> Result<Vec<Vec<u8>>> {
    let doc = Document::load_mem(pdf_bytes).map_err(pdf_error)?;
    let pages = doc.get_pages();
    let page_num = u32::try_from(page_number).unwrap_or(u32::MAX);
    let Some(page_id) = pages.get(&page_num) else {
        return Err(CoreError::PdfText(format!("page {page_number} not found")));
    };
    let mut current_id = *page_id;
    for _ in 0..10 {
        let Ok(page_obj) = doc.get_object(current_id) else {
            return Ok(Vec::new());
        };
        let Ok(dict) = page_obj.as_dict() else {
            return Ok(Vec::new());
        };
        if let Ok(resources) = dict.get(b"Resources") {
            let resources = resolve(&doc, resources);
            if let Ok(resources) = resources.as_dict()
                && let Ok(xobjects) = resources.get(b"XObject")
            {
                let xobjects = resolve(&doc, xobjects);
                let mut images = Vec::new();
                if let Ok(xobjects) = xobjects.as_dict() {
                    for (_, obj) in xobjects.iter() {
                        let resolved = resolve(&doc, obj);
                        if let Ok(stream) = resolved.as_stream()
                            && is_jpeg_image(stream)
                        {
                            images.push(stream.content.clone());
                        }
                    }
                }
                return Ok(images);
            }
        }
        match dict.get(b"Parent").and_then(Object::as_reference) {
            Ok(parent_id) => current_id = parent_id,
            Err(_) => return Ok(Vec::new()),
        }
    }
    Ok(Vec::new())
}

fn build_proposals(
    segment_input: &[SegmentPage],
    recognized: &[RecognizedPage],
    classifications: &[PageClassification],
) -> Result<(Vec<BlockProposal>, Vec<LinkProposal>)> {
    let segments: Vec<SegmentProposal> = segment_pages(segment_input, classifications)?;
    let mut proposals: Vec<BlockProposal> = Vec::with_capacity(segments.len());
    for segment in &segments {
        let subset: Vec<RecognizedPage> = recognized
            .iter()
            .filter(|page| segment.page_numbers.contains(&page.page_number))
            .cloned()
            .collect();
        let fields = extract_fields(&segment.type_id, &subset);
        let doc_type = get_type(&segment.type_id)
            .ok_or_else(|| CoreError::UnknownDocumentType(segment.type_id.clone()))?;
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
        let invalid = invalid_fields(&fields);
        let status = if doc_type.beta
            || !missing_required.is_empty()
            || !invalid.is_empty()
            || segment.confidence < AUTO_APPROVE_MIN_CONFIDENCE
        {
            "revisar".to_owned()
        } else {
            "aprovado".to_owned()
        };
        proposals.push(BlockProposal {
            type_id: segment.type_id.clone(),
            page_numbers: segment.page_numbers.clone(),
            confidence: segment.confidence,
            status,
            fields,
            missing_required,
            invalid_fields: invalid,
        });
    }
    let link_documents: Vec<LinkDocument> = proposals
        .iter()
        .map(|proposal| LinkDocument {
            type_id: proposal.type_id.clone(),
            fields: proposal.fields.clone(),
        })
        .collect();
    let links = build_links(&link_documents);
    Ok((proposals, links))
}

fn engine_name_for(recognized: &[RecognizedPage]) -> String {
    let sources: BTreeSet<&str> = recognized
        .iter()
        .map(|page| page.source.as_str())
        .filter(|source| !source.is_empty())
        .collect();
    if sources.is_empty() {
        "none".to_owned()
    } else {
        sources.into_iter().collect::<Vec<_>>().join("+")
    }
}

/// Recognizes, classifies and segments one block PDF without filing
/// anything. `ocr`, when supplied, recognizes pages whose text layer
/// is too thin (embedded page images).
pub async fn prepare_block(
    paths: &Paths,
    store: &Store,
    ocr: Option<&dyn OcrEngine>,
    pdf_path: &Path,
) -> Result<PreparedBlock> {
    if !pdf_path.is_file() {
        return Err(CoreError::PdfText(format!(
            "pdf file not found: {}",
            pdf_path.display()
        )));
    }
    let bytes = fs::read(pdf_path)?;
    let sha256 = sha256_hex(&bytes);
    let originals = paths.originals_dir();
    fs::create_dir_all(&originals)?;
    let original_path = originals.join(format!("{sha256}.pdf"));

    if let Some(existing) = store.find_block_by_hash(&sha256)? {
        let stored_pages = store.list_pages(existing.id)?;
        // Pages first recognized without OCR stay empty forever if
        // reused blindly; re-recognize them when an engine is now
        // available — but only pages OCR could actually attempt
        // (embedded images present, this engine not yet tried) and
        // never once the block was confirmed (deleting it would
        // cascade away filed-document provenance).
        let already_confirmed = {
            let mut confirmed = false;
            for page in &stored_pages {
                if store.document_id_for_page(page.id)?.is_some() {
                    confirmed = true;
                    break;
                }
            }
            confirmed
        };
        let needs_ocr = !already_confirmed
            && ocr.is_some_and(|engine| {
                stored_pages.iter().any(|page| {
                    !page.has_text_layer
                        && page.text.trim().is_empty()
                        && page.image_count > 0
                        && page.source != engine.name()
                })
            });
        if existing.status == "processado" && !needs_ocr {
            copy_original(pdf_path, &original_path)?;
            let recognized: Vec<RecognizedPage> = stored_pages
                .iter()
                .map(|page| RecognizedPage {
                    page_number: page.number,
                    text: page.text.clone(),
                    confidence: page.ocr_confidence,
                    source: page.source.clone(),
                })
                .collect();
            let segment_input: Vec<SegmentPage> = stored_pages
                .iter()
                .map(|page| SegmentPage {
                    number: page.number,
                    text: page.text.clone(),
                    text_chars: page.text_chars,
                    is_blank: page.is_blank,
                })
                .collect();
            let classifications: Vec<PageClassification> = stored_pages
                .iter()
                .map(|page| PageClassification {
                    page_number: page.number,
                    type_id: page.doc_type.clone(),
                    confidence: page.confidence,
                    scores: std::collections::BTreeMap::new(),
                })
                .collect();
            let (proposals, links) =
                build_proposals(&segment_input, &recognized, &classifications)?;
            return Ok(PreparedBlock {
                block_id: existing.id,
                sha256,
                original_path,
                page_count: existing.page_count,
                proposals,
                links,
                engine_name: engine_name_for(&recognized),
            });
        }
        store.delete_block(existing.id)?;
    }

    // Validate/recognize before caching the original, so a corrupt
    // PDF never leaves an orphaned copy in the originals cache.
    let text_layer_pages = TextLayerOcr.recognize(pdf_path, &[]).await?;
    if text_layer_pages.is_empty() {
        return Err(CoreError::PdfText("pdf has no pages".to_owned()));
    }
    copy_original(pdf_path, &original_path)?;
    let page_count = text_layer_pages.len();

    let mut recognized: Vec<RecognizedPage> = Vec::with_capacity(page_count);
    let mut segment_input: Vec<SegmentPage> = Vec::with_capacity(page_count);
    let mut stored_pages: Vec<StoredPage> = Vec::with_capacity(page_count);
    let mut classifications: Vec<PageClassification> = Vec::with_capacity(page_count);
    for layer_page in &text_layer_pages {
        let number = layer_page.page_number;
        let has_text_layer = layer_page.confidence > 0.0;
        let images = embedded_page_images(&bytes, number).unwrap_or_default();
        // Text-layer pages classify by their text alone (Python keeps
        // their image_count at 0); only thin pages carry image counts.
        let image_count = if has_text_layer { 0 } else { images.len() };
        let mut page = if has_text_layer {
            layer_page.clone()
        } else if let Some(engine) = ocr
            && let Some(image) = images.iter().max_by_key(|bytes| bytes.len())
        {
            let scanned = ScannedPage {
                bytes: image.clone(),
                content_type: "image/jpeg".to_owned(),
            };
            let mut pages = engine.recognize(&original_path, &[scanned]).await?;
            let mut page = pages.pop().unwrap_or(RecognizedPage {
                page_number: number,
                text: String::new(),
                confidence: 0.0,
                source: engine.name().to_owned(),
            });
            // Engines number pages within the slice they were given;
            // the block page number is authoritative here.
            page.page_number = number;
            page.source = engine.name().to_owned();
            page
        } else {
            layer_page.clone()
        };
        page.page_number = number;
        let text_chars = non_ws_chars(&page.text);
        let is_blank = text_chars == 0 && image_count == 0;
        let mut classification =
            classify_page(&page.text, number, Some(text_chars), image_count, is_blank);
        if classification.type_id == "nfe" && nfe_key_digits(&page.text).is_some() {
            classification.confidence = classification.confidence.max(0.97);
        }
        stored_pages.push(StoredPage {
            id: 0,
            number,
            doc_type: classification.type_id.clone(),
            confidence: classification.confidence,
            has_text_layer,
            text_chars,
            image_count,
            is_blank,
            source: page.source.clone(),
            ocr_confidence: page.confidence,
            text: page.text.clone(),
        });
        segment_input.push(SegmentPage {
            number,
            text: page.text.clone(),
            text_chars,
            is_blank,
        });
        recognized.push(page);
        classifications.push(classification);
    }

    let block_id = store.create_block(&sha256, page_count, "processando")?;
    store.create_pages(block_id, &stored_pages)?;
    let (proposals, links) = build_proposals(&segment_input, &recognized, &classifications)?;
    store.update_block_status(block_id, "processado")?;

    Ok(PreparedBlock {
        block_id,
        sha256,
        original_path,
        page_count,
        proposals,
        links,
        engine_name: engine_name_for(&recognized),
    })
}

/// Files every segment of a prepared block into one convenio through
/// the single-document confirm path and persists the links. Fails
/// fast on the first error; segments filed before the error stay
/// filed (the caller can inspect them in the catalog).
pub fn confirm_block(
    paths: &Paths,
    store: &Store,
    prepared: &PreparedBlock,
    convenio_id: i64,
    parcela: Option<String>,
) -> Result<Vec<crate::intake::IntakeResult>> {
    store
        .get_convenio(convenio_id)?
        .ok_or_else(|| CoreError::ConvenioNotFound(convenio_id.to_string()))?;

    let stored_pages = store.list_pages(prepared.block_id)?;
    let page_id_by_number: std::collections::BTreeMap<usize, i64> = stored_pages
        .iter()
        .map(|page| (page.number, page.id))
        .collect();

    let mut results = Vec::with_capacity(prepared.proposals.len());
    let mut document_ids = Vec::with_capacity(prepared.proposals.len());
    for proposal in prepared.proposals.iter() {
        // Validate the segment type up front (classify only emits
        // catalog ids, but keep the confirm path total).
        let (doc_type, _convenio) =
            ensure_type_and_convenio(store, &proposal.type_id, convenio_id)?;
        let page_ids: Vec<i64> = proposal
            .page_numbers
            .iter()
            .map(|number| page_id_by_number.get(number).copied())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| CoreError::InvalidField {
                name: "block".to_owned(),
                reason: "proposal page is not stored for this block".to_owned(),
            })?;
        // Idempotent resume: a segment whose first page already maps
        // to a filed document is returned as-is, never re-filed.
        if let Some(first_page) = page_ids.first()
            && let Some(existing_id) = store.document_id_for_page(*first_page)?
        {
            let existing =
                store
                    .get_document(existing_id)?
                    .ok_or_else(|| CoreError::InvalidField {
                        name: "block".to_owned(),
                        reason: "linked document is missing".to_owned(),
                    })?;
            if existing.convenio_id != convenio_id {
                return Err(CoreError::InvalidField {
                    name: "block".to_owned(),
                    reason: "block segment already filed into a different convenio".to_owned(),
                });
            }
            // Recompute against the stored document's own type (not
            // the proposal's), including the confidence gate, and
            // persist when the verdict changes: a document filed
            // under older rules must not keep a stale `aprovado`.
            let resumed_type = get_type(&existing.doc_type).unwrap_or(doc_type);
            let missing_required: Vec<String> = resumed_type
                .required_fields
                .iter()
                .filter(|name| {
                    !existing
                        .fields
                        .iter()
                        .any(|field| field.name == **name && !field.value.trim().is_empty())
                })
                .map(|name| (*name).to_owned())
                .collect();
            let resumed_invalid = invalid_fields(&existing.fields);
            let status = if resumed_type.beta
                || !missing_required.is_empty()
                || !resumed_invalid.is_empty()
                || proposal.confidence < AUTO_APPROVE_MIN_CONFIDENCE
            {
                STATUS_REVIEW.to_owned()
            } else {
                existing.status.clone()
            };
            if status != existing.status {
                store.update_document_status(existing_id, &status)?;
            }
            document_ids.push(existing_id);
            results.push(crate::intake::IntakeResult {
                document_id: existing.id,
                file_path: PathBuf::from(existing.file_path),
                status,
                fields: existing.fields,
                missing_required,
                invalid_fields: resumed_invalid,
                page_count: proposal.page_numbers.len(),
            });
            continue;
        }
        let split_bytes = split_pdf_pages(&prepared.original_path, &proposal.page_numbers)?;
        let source_path = crate::intake::new_cache_source_path(paths)?;
        fs::write(&source_path, &split_bytes)?;
        let prepared_scan = PreparedScan {
            convenio_id,
            parcela: parcela.clone(),
            doc_type: proposal.type_id.clone(),
            source_path,
            page_count: proposal.page_numbers.len(),
            proposals: proposal.fields.clone(),
            ocr_name: prepared.engine_name.clone(),
            proposal_confidence: proposal.confidence,
            block_page_ids: page_ids.clone(),
        };
        let result = match confirm_scan(store, &prepared_scan, Vec::new()) {
            Ok(result) => result,
            Err(error) => {
                let _ = prepared_scan.discard();
                return Err(error);
            }
        };
        let _ = prepared_scan.discard();
        document_ids.push(result.document_id);
        results.push(result);
    }

    for link in &prepared.links {
        if let (Some(source), Some(target)) = (
            document_ids.get(link.source_index),
            document_ids.get(link.target_index),
        ) {
            store.add_link(
                *source,
                *target,
                &link.relation,
                link.confidence,
                &link.evidence,
            )?;
        }
    }
    let _ = store.add_audit(
        "block",
        prepared.block_id,
        "ingested",
        &format!(
            "pages={} documents={} links={}",
            prepared.page_count,
            prepared.proposals.len(),
            prepared.links.len()
        ),
    );
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filing::ensure_convenio_tree;
    use crate::ocr::test_support::minimal_pdf_pages;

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

    // Fictitious synthetic block, hand-built in-test (mirrors the
    // Python synthetic fixtures on `main` with fictitious values).
    fn synthetic_block() -> Vec<u8> {
        minimal_pdf_pages(&[
            &[
                "MUNICIPIO DE TESTE",
                "NOTA DE EMPENHO",
                "100-1/2026",
                "Data de Emissao: 05/01/2026",
                "VALOR DESTE EMPENHO:",
                "1.000,00",
            ],
            &[
                "FUNDO MUNICIPAL DE TESTE",
                "Nota de Liquidacao",
                "1234/2026",
                "10/01/2026",
                "100-1/2026",
                "VALOR LIQUIDADO:",
                "1.000,00",
                "VALOR RETIDO:",
                "10,00",
                "VALOR LIQUIDO:",
                "990,00",
            ],
            &[
                "COMPROVANTE DE PAGAMENTO",
                "Banco do Brasil",
                "DATA DO PAGAMENTO",
                "20/01/2026",
                "VALOR DO DOCUMENTO",
                "990,00",
            ],
        ])
    }

    #[tokio::test]
    async fn prepare_block_segments_without_filing_then_confirm_files_each_segment() {
        let (dir, paths, store, convenio_id) = setup();
        let input = dir.path().join("block.pdf");
        fs::write(&input, synthetic_block()).expect("write block pdf");

        let prepared = prepare_block(&paths, &store, None, &input)
            .await
            .expect("prepare block");
        assert_eq!(prepared.page_count, 3);
        let types: Vec<&str> = prepared
            .proposals
            .iter()
            .map(|proposal| proposal.type_id.as_str())
            .collect();
        assert_eq!(
            types,
            vec!["nota_empenho", "nota_liquidacao", "comprovante_pagamento"]
        );
        let pages: Vec<&Vec<usize>> = prepared
            .proposals
            .iter()
            .map(|proposal| &proposal.page_numbers)
            .collect();
        assert_eq!(pages, vec![&vec![1], &vec![2], &vec![3]]);
        assert!(
            prepared.links.iter().any(|link| {
                link.source_index == 1
                    && link.target_index == 0
                    && link.relation == "refers_to_commitment"
            }),
            "{:?}",
            prepared.links
        );
        assert!(
            prepared.links.iter().any(|link| {
                link.source_index == 2 && link.target_index == 1 && link.relation == "pays"
            }),
            "{:?}",
            prepared.links
        );
        // Nothing filed before confirmation.
        let convenio_folder = paths.convenios_root.join("convenio-teste");
        let filed_before: usize = [
            "Empenhos",
            "Notas de Liquidação",
            "Comprovantes de Transferência",
        ]
        .iter()
        .map(|sub| {
            fs::read_dir(convenio_folder.join(sub))
                .expect("subdir")
                .count()
        })
        .sum();
        assert_eq!(filed_before, 0);

        let results =
            confirm_block(&paths, &store, &prepared, convenio_id, None).expect("confirm block");
        assert_eq!(results.len(), 3);
        for result in &results {
            assert!(result.file_path.is_file(), "{}", result.file_path.display());
            assert_eq!(result.page_count, 1);
        }
        let links = store.list_links().expect("links");
        assert!(links.len() >= 2, "{links:?}");

        // Re-preparing the same content reuses the stored block.
        let again = prepare_block(&paths, &store, None, &input)
            .await
            .expect("prepare again");
        assert_eq!(again.block_id, prepared.block_id);
        assert_eq!(again.proposals.len(), 3);
        assert_eq!(store.list_blocks().expect("blocks").len(), 1);
    }

    #[tokio::test]
    async fn thin_page_block_proposes_outro() {
        let (dir, paths, store, _convenio_id) = setup();
        let input = dir.path().join("thin.pdf");
        fs::write(&input, minimal_pdf_pages(&[&["hi"]])).expect("write pdf");
        let prepared = prepare_block(&paths, &store, None, &input)
            .await
            .expect("prepare thin");
        assert_eq!(prepared.proposals.len(), 1);
        assert_eq!(prepared.proposals[0].type_id, "outro");
        assert!(prepared.proposals[0].fields.is_empty());
    }

    #[tokio::test]
    async fn split_keeps_only_selected_page_content() {
        let (dir, _paths, _store, _convenio_id) = setup();
        let input = dir.path().join("block.pdf");
        fs::write(&input, synthetic_block()).expect("write block pdf");
        let split = split_pdf_pages(&input, &[2]).expect("split");
        let split_path = dir.path().join("split.pdf");
        fs::write(&split_path, &split).expect("write split");
        let pages = TextLayerOcr
            .recognize(&split_path, &[])
            .await
            .expect("recognize split");
        assert_eq!(pages.len(), 1);
        assert!(
            pages[0].text.contains("Nota de Liquidacao"),
            "{}",
            pages[0].text
        );
        assert!(split_pdf_pages(&input, &[9]).is_err());
        assert!(split_pdf_pages(&input, &[2, 2]).is_err());
    }

    /// Hand-built 2-page PDF: page 1 text layer, page 2 only an
    /// embedded JPEG image XObject (dummy bytes; lopdf extracts the
    /// stream without decoding it).
    fn pdf_with_image_page() -> Vec<u8> {
        let content1 = "BT /F1 12 Tf 1 0 0 1 72 720 Tm (COMPROVANTE DE PAGAMENTO) Tj ET\n\
            BT /F1 12 Tf 1 0 0 1 72 706 Tm (DATA DO PAGAMENTO) Tj ET\n\
            BT /F1 12 Tf 1 0 0 1 72 692 Tm (20/01/2026) Tj ET\n\
            BT /F1 12 Tf 1 0 0 1 72 678 Tm (VALOR DO DOCUMENTO) Tj ET\n\
            BT /F1 12 Tf 1 0 0 1 72 664 Tm (990,00) Tj ET\n";
        let jpeg: &[u8] = b"\xff\xd8\xff\xd9fake-jpeg-payload";
        let mut objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>".to_vec(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 5 0 R \
              /Resources << /Font << /F1 7 0 R >> >> >>"
                .to_string()
                .into_bytes(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R \
              /Resources << /XObject << /Im1 8 0 R >> >> >>"
                .to_vec(),
            format!(
                "<< /Length {} >>\nstream\n{content1}endstream",
                content1.len()
            )
            .into_bytes(),
            b"<< /Length 0 >>\nstream\nendstream".to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        ];
        let mut image_obj = format!(
            "<< /Type /XObject /Subtype /Image /Width 1 /Height 1 \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg.len()
        )
        .into_bytes();
        image_obj.extend_from_slice(jpeg);
        image_obj.extend_from_slice(b"\nendstream");
        objects.push(image_obj);

        let mut pdf = Vec::from(&b"%PDF-1.4\n"[..]);
        let mut offsets = Vec::new();
        for (index, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            pdf.extend_from_slice(body);
            pdf.extend_from_slice(b"\nendobj\n");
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

    struct FakeImageOcr;

    #[async_trait::async_trait]
    impl OcrEngine for FakeImageOcr {
        async fn recognize(
            &self,
            _pdf_path: &Path,
            _pages: &[ScannedPage],
        ) -> Result<Vec<RecognizedPage>> {
            // Fictitious synthetic OCR output for tests only. Like a
            // real engine, pages are numbered within the given slice.
            Ok(vec![RecognizedPage {
                page_number: 1,
                text: "MUNICIPIO DE TESTE\nNOTA DE EMPENHO\n100-1/2026\n\
                       Data de Emissao: 05/01/2026\nCREDOR: FORNECEDOR TESTE LTDA\n\
                       VALOR DESTE EMPENHO:\n1.000,00"
                    .to_owned(),
                confidence: 0.9,
                source: "fake-ocr".to_owned(),
            }])
        }

        fn name(&self) -> &str {
            "fake-ocr"
        }
    }

    #[tokio::test]
    async fn ocr_pages_keep_their_block_page_numbers() {
        let (dir, paths, store, convenio_id) = setup();
        let input = dir.path().join("image-block.pdf");
        fs::write(&input, pdf_with_image_page()).expect("write pdf");

        let prepared = prepare_block(&paths, &store, Some(&FakeImageOcr), &input)
            .await
            .expect("prepare block");
        assert_eq!(prepared.page_count, 2);
        let types_pages: Vec<(&str, &Vec<usize>)> = prepared
            .proposals
            .iter()
            .map(|proposal| (proposal.type_id.as_str(), &proposal.page_numbers))
            .collect();
        assert_eq!(
            types_pages,
            vec![
                ("comprovante_pagamento", &vec![1]),
                ("nota_empenho", &vec![2])
            ]
        );
        let numero = prepared.proposals[1]
            .fields
            .iter()
            .find(|field| field.name == "numero")
            .map(|field| field.value.as_str());
        assert_eq!(numero, Some("100-1/2026"));

        // Confirming twice must not duplicate documents (resume path).
        let first = confirm_block(&paths, &store, &prepared, convenio_id, None).expect("confirm");
        let second =
            confirm_block(&paths, &store, &prepared, convenio_id, None).expect("confirm again");
        let first_ids: Vec<i64> = first.iter().map(|result| result.document_id).collect();
        let second_ids: Vec<i64> = second.iter().map(|result| result.document_id).collect();
        assert_eq!(first_ids, second_ids);
    }

    #[tokio::test]
    async fn resume_rejects_other_convenio_and_repairs_stale_status() {
        let (dir, paths, store, convenio_id) = setup();
        let input = dir.path().join("block.pdf");
        fs::write(&input, synthetic_block()).expect("write block pdf");
        let prepared = prepare_block(&paths, &store, None, &input)
            .await
            .expect("prepare block");
        let first = confirm_block(&paths, &store, &prepared, convenio_id, None).expect("confirm");
        let first_id = first[0].document_id;

        let other_folder = paths.convenios_root.join("convenio-outro");
        ensure_convenio_tree(&other_folder).expect("other tree");
        let other_id = store
            .upsert_convenio(
                "0002/2099",
                "outro",
                "",
                "convenio-outro",
                &other_folder.to_string_lossy(),
            )
            .expect("other convenio");
        assert!(
            confirm_block(&paths, &store, &prepared, other_id, None).is_err(),
            "resume into a different convenio must fail"
        );

        // Simulate a stale auto-approval from an older build, then
        // resume with a now-low proposal confidence: the result and
        // the stored row must both move to `revisar`.
        store
            .update_document_status(first_id, "aprovado")
            .expect("force stale status");
        let mut stale = prepared.clone();
        stale.proposals[0].confidence = 0.45;
        let resumed = confirm_block(&paths, &store, &stale, convenio_id, None).expect("resume");
        assert_eq!(resumed[0].document_id, first_id);
        assert_eq!(resumed[0].status, "revisar");
        let stored = store
            .get_document(first_id)
            .expect("get")
            .expect("document");
        assert_eq!(stored.status, "revisar");
    }

    #[test]
    fn copy_original_failure_leaves_no_partial_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("original.pdf");
        assert!(copy_original(&dir.path().join("missing.pdf"), &target).is_err());
        assert!(!target.exists());
    }

    #[test]
    fn resolve_terminates_on_cyclic_references() {
        let mut doc = Document::with_version("1.5");
        let id5 = doc.new_object_id();
        let id6 = doc.new_object_id();
        doc.objects.insert(id5, Object::Reference(id6));
        doc.objects.insert(id6, Object::Reference(id5));
        let start = Object::Reference(id5);
        let resolved = resolve(&doc, &start);
        assert!(matches!(resolved, Object::Reference(_)));
    }
}
