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

use chrono::Utc;
use lopdf::{Document, Object};
use sha2::{Digest, Sha256};

use crate::catalog::get_type;
use crate::classify::{PageClassification, classify_page};
use crate::extract::{extract_fields, nfe_key_digits};
use crate::intake::{
    AUTO_APPROVE_MIN_CONFIDENCE, PreparedScan, confirm_scan, ensure_type_and_convenio,
    invalid_fields,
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
    loop {
        match obj {
            Object::Reference(id) => match doc.get_object(*id) {
                Ok(next) => obj = next,
                Err(_) => return obj,
            },
            _ => return obj,
        }
    }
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
    recognized: &[RecognizedPage],
    classifications: &[PageClassification],
) -> Result<(Vec<BlockProposal>, Vec<LinkProposal>)> {
    let segment_input: Vec<SegmentPage> = recognized
        .iter()
        .map(|page| SegmentPage {
            number: page.page_number,
            text: page.text.clone(),
            text_chars: non_ws_chars(&page.text),
            is_blank: page.text.trim().is_empty() && page.confidence == 0.0,
        })
        .collect();
    let segments: Vec<SegmentProposal> = segment_pages(&segment_input, classifications)?;
    let mut proposals: Vec<BlockProposal> = Vec::with_capacity(segments.len());
    for segment in &segments {
        let subset: Vec<RecognizedPage> = recognized
            .iter()
            .filter(|page| segment.page_numbers.contains(&page.page_number))
            .cloned()
            .collect();
        let fields = extract_fields(&segment.type_id, &subset);
        let doc_type = get_type(&segment.type_id).expect("classified type is in catalog");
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
    if !original_path.is_file() {
        fs::copy(pdf_path, &original_path)?;
    }

    if let Some(existing) = store.find_block_by_hash(&sha256)? {
        if existing.status == "processado" {
            let stored_pages = store.list_pages(existing.id)?;
            let recognized: Vec<RecognizedPage> = stored_pages
                .iter()
                .map(|page| RecognizedPage {
                    page_number: page.number,
                    text: page.text.clone(),
                    confidence: page.confidence,
                    source: page.source.clone(),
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
            let (proposals, links) = build_proposals(&recognized, &classifications)?;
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

    let text_layer_pages = TextLayerOcr.recognize(&original_path, &[]).await?;
    if text_layer_pages.is_empty() {
        return Err(CoreError::PdfText("pdf has no pages".to_owned()));
    }
    let page_count = text_layer_pages.len();

    let mut recognized: Vec<RecognizedPage> = Vec::with_capacity(page_count);
    let mut stored_pages: Vec<StoredPage> = Vec::with_capacity(page_count);
    let mut classifications: Vec<PageClassification> = Vec::with_capacity(page_count);
    for layer_page in &text_layer_pages {
        let number = layer_page.page_number;
        let images = embedded_page_images(&bytes, number).unwrap_or_default();
        let image_count = images.len();
        let page = if layer_page.confidence > 0.0 {
            layer_page.clone()
        } else if let Some(engine) = ocr
            && let Some(image) = images.iter().max_by_key(|bytes| bytes.len())
        {
            let scanned = ScannedPage {
                bytes: image.clone(),
                content_type: "image/jpeg".to_owned(),
            };
            let mut pages = engine.recognize(&original_path, &[scanned]).await?;
            pages.pop().unwrap_or(RecognizedPage {
                page_number: number,
                text: String::new(),
                confidence: 0.0,
                source: engine.name().to_owned(),
            })
        } else {
            layer_page.clone()
        };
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
            has_text_layer: layer_page.confidence > 0.0,
            text_chars,
            image_count,
            is_blank,
            source: page.source.clone(),
            text: page.text.clone(),
        });
        recognized.push(page);
        classifications.push(classification);
    }

    let block_id = store.create_block(&sha256, page_count, "processando")?;
    store.create_pages(block_id, &stored_pages)?;
    let (proposals, links) = build_proposals(&recognized, &classifications)?;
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

    let mut results = Vec::with_capacity(prepared.proposals.len());
    let mut document_ids = Vec::with_capacity(prepared.proposals.len());
    for (index, proposal) in prepared.proposals.iter().enumerate() {
        // Validate the segment type up front (classify only emits
        // catalog ids, but keep the confirm path total).
        ensure_type_and_convenio(store, &proposal.type_id, convenio_id)?;
        let split_bytes = split_pdf_pages(&prepared.original_path, &proposal.page_numbers)?;
        let stamp = Utc::now().format("%Y%m%d%H%M%S").to_string();
        let cache_dir = paths.scans_dir().join(format!(
            "block{}-{index}-{stamp}-{}",
            prepared.block_id,
            std::process::id()
        ));
        fs::create_dir_all(&cache_dir)?;
        let source_path = cache_dir.join("source.pdf");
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
        };
        let result = confirm_scan(store, &prepared_scan, Vec::new())?;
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
    }
}
