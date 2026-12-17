//! Page grouping into document proposals.
//!
//! Ported from the Python segmenter on `main` (`core/segment.py`):
//! explicit `Pagina X de Y` numbering keeps pages together, strong
//! titles start new documents, blank/thin pages continue the current
//! document, and continuation-friendly types absorb look-alike pages.

use crate::classify::{
    PageClassification, classify_normalize, continuation_score, ordem_digit, ordem_servico_title,
    pattern_matches, title_patterns,
};
use crate::{CoreError, Result};

/// One page as seen by segmentation (text already recognized).
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentPage {
    pub number: usize,
    pub text: String,
    pub text_chars: usize,
    pub is_blank: bool,
}

/// A group of consecutive pages proposed as one document.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentProposal {
    pub type_id: String,
    pub page_numbers: Vec<usize>,
    pub confidence: f64,
    /// `proposto` or `revisar` (segmentation-level status; intake
    /// recomputes the final status from fields and validations).
    pub status: String,
}

const CONTINUATION_FRIENDLY: &[&str] = &[
    "contrato",
    "aditivo",
    "relatorio_medicao",
    "boletim_medicao",
    "ordem_compra_servico",
    "licitacao",
    "plano_trabalho",
    "fotos",
    "outro",
];

const STRONG_TITLES: &[&str] = &[
    "nota de liquidacao",
    "nota de empenho",
    "nota de despesa",
    "danfe",
    "nfs-e",
    "danfse",
    "boletim de medicao",
    "relatorio medicao",
    "relatorio de medicao",
];

/// Title check with the classifier's regex-aware matcher. This is an
/// intentional divergence from Python, whose `_has_title` searched
/// the pattern strings literally (so e.g. `nfs-?e` never matched
/// "NFSe" and consecutive titled pages merged); the Rust semantics
/// match what a human reader would call a title.
fn has_title(text: &str, type_id: &str) -> bool {
    let normalized = classify_normalize(text);
    title_patterns(type_id)
        .iter()
        .any(|pattern| pattern_matches(pattern, &normalized))
}

/// Parses `Pagina X de Y` (or `Pag. X/Y`) numbering from page text.
fn page_numbering(text: &str) -> Option<(usize, usize)> {
    let chars: Vec<char> = classify_normalize(text).chars().collect();
    let mut i = 0;
    while i + 2 < chars.len() {
        if chars[i] != 'p' || chars[i + 1] != 'a' || chars[i + 2] != 'g' {
            i += 1;
            continue;
        }
        let mut j = i + 3;
        if chars[j..].starts_with(&['i', 'n', 'a']) {
            j += 3;
        }
        if j < chars.len() && chars[j] == '.' {
            j += 1;
        }
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let current_start = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j == current_start {
            i += 1;
            continue;
        }
        let current: usize = chars[current_start..j]
            .iter()
            .collect::<String>()
            .parse()
            .ok()?;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        if chars[j..].starts_with(&['d', 'e']) {
            j += 2;
        } else if j < chars.len() && chars[j] == '/' {
            j += 1;
        } else {
            i += 1;
            continue;
        }
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let total_start = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j == total_start {
            i += 1;
            continue;
        }
        let total: usize = chars[total_start..j]
            .iter()
            .collect::<String>()
            .parse()
            .ok()?;
        if (1..=current).contains(&1) && current <= total && total <= 200 && current >= 1 {
            return Some((current, total));
        }
        i += 1;
    }
    None
}

fn strong_new_title(page: &SegmentPage, classification: &PageClassification) -> bool {
    if classification.confidence < 0.7 {
        return false;
    }
    let normalized = classify_normalize(&page.text);
    let head = normalized.lines().take(15).collect::<Vec<_>>().join("\n");
    ordem_digit(&head, "ordem de compra")
        || ordem_servico_title(&head)
        || STRONG_TITLES.iter().any(|title| head.contains(title))
}

fn looks_like_continuation(page: &SegmentPage, current_type: &str) -> bool {
    if page.is_blank || page.text_chars < 25 {
        return true;
    }
    if continuation_score(&page.text, current_type) <= 0 {
        return false;
    }
    if matches!(current_type, "relatorio_medicao" | "boletim_medicao") {
        let normalized = classify_normalize(&page.text);
        let head = normalized.lines().take(12).collect::<Vec<_>>().join("\n");
        if ordem_digit(&head, "ordem de compra") || ordem_servico_title(&head) {
            return false;
        }
    }
    true
}

/// Groups classified pages into document proposals.
pub fn segment_pages(
    pages: &[SegmentPage],
    classifications: &[PageClassification],
) -> Result<Vec<DocumentProposal>> {
    if pages.len() != classifications.len() {
        return Err(CoreError::InvalidField {
            name: "segment_pages".to_owned(),
            reason: "pages and classifications must have the same length".to_owned(),
        });
    }
    let mut documents: Vec<DocumentProposal> = Vec::new();
    let mut remaining_pages: usize = 0;

    let start = |documents: &mut Vec<DocumentProposal>,
                 remaining: &mut usize,
                 page: &SegmentPage,
                 classification: &PageClassification,
                 numbering: Option<(usize, usize)>| {
        documents.push(DocumentProposal {
            type_id: classification.type_id.clone(),
            page_numbers: vec![page.number],
            confidence: classification.confidence,
            status: "revisar".to_owned(),
        });
        *remaining = match numbering {
            Some((1, total)) => total - 1,
            _ => 0,
        };
    };

    for (page, classification) in pages.iter().zip(classifications.iter()) {
        let numbering = page_numbering(&page.text);
        if documents.is_empty() {
            start(
                &mut documents,
                &mut remaining_pages,
                page,
                classification,
                numbering,
            );
            continue;
        }
        let blank = page.is_blank;

        if blank {
            documents
                .last_mut()
                .expect("current")
                .page_numbers
                .push(page.number);
            continue;
        }
        if let Some((current_page, total)) = numbering
            && current_page > 1
        {
            documents
                .last_mut()
                .expect("current")
                .page_numbers
                .push(page.number);
            remaining_pages = total.saturating_sub(current_page);
            continue;
        }

        let force_new = strong_new_title(page, classification);
        if remaining_pages > 0 {
            if force_new {
                remaining_pages = 0;
            } else {
                documents
                    .last_mut()
                    .expect("current")
                    .page_numbers
                    .push(page.number);
                remaining_pages -= 1;
                if numbering.is_some_and(|(current_page, total)| current_page == total) {
                    remaining_pages = 0;
                }
                continue;
            }
        }

        let current_type = documents.last().expect("current").type_id.clone();
        let same_type = classification.type_id == current_type;
        let current_has_title = has_title(&page.text, &current_type);

        if !force_new && same_type {
            if current_has_title && classification.confidence >= 0.9 {
                start(
                    &mut documents,
                    &mut remaining_pages,
                    page,
                    classification,
                    numbering,
                );
            } else {
                documents
                    .last_mut()
                    .expect("current")
                    .page_numbers
                    .push(page.number);
                if numbering.is_some_and(|(current_page, _)| current_page == 1) {
                    remaining_pages = numbering.expect("numbering").1 - 1;
                }
            }
            continue;
        }
        if !force_new && classification.type_id == "fotos" {
            if current_type == "fotos" {
                documents
                    .last_mut()
                    .expect("current")
                    .page_numbers
                    .push(page.number);
            } else {
                start(
                    &mut documents,
                    &mut remaining_pages,
                    page,
                    classification,
                    numbering,
                );
            }
            continue;
        }
        if !force_new
            && classification.type_id == "outro"
            && looks_like_continuation(page, &current_type)
        {
            documents
                .last_mut()
                .expect("current")
                .page_numbers
                .push(page.number);
            continue;
        }
        if !force_new
            && CONTINUATION_FRIENDLY.contains(&current_type.as_str())
            && looks_like_continuation(page, &current_type)
        {
            documents
                .last_mut()
                .expect("current")
                .page_numbers
                .push(page.number);
            if numbering.is_some_and(|(current_page, _)| current_page == 1) {
                remaining_pages = numbering.expect("numbering").1 - 1;
            }
            continue;
        }
        start(
            &mut documents,
            &mut remaining_pages,
            page,
            classification,
            numbering,
        );
    }

    for document in &mut documents {
        if document.page_numbers.len() > 1 {
            let confidences: Vec<f64> = classifications
                .iter()
                .filter(|item| document.page_numbers.contains(&item.page_number))
                .map(|item| item.confidence)
                .collect();
            if !confidences.is_empty() {
                #[allow(clippy::cast_precision_loss)]
                let mean = confidences.iter().sum::<f64>() / confidences.len() as f64;
                document.confidence = mean.min(0.99);
            }
        }
        document.status = if document.confidence < 0.9 {
            "revisar".to_owned()
        } else {
            "proposto".to_owned()
        };
    }
    Ok(documents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::PageClassification;
    use std::collections::BTreeMap;

    // Fictitious synthetic layouts, generated for tests only (mirrors
    // the Python segmenter tests on `main`).
    fn page(number: usize, text: &str) -> SegmentPage {
        SegmentPage {
            number,
            text: text.to_owned(),
            text_chars: text.chars().count(),
            is_blank: false,
        }
    }

    fn classification(number: usize, type_id: &str, confidence: f64) -> PageClassification {
        PageClassification {
            page_number: number,
            type_id: type_id.to_owned(),
            confidence,
            scores: BTreeMap::new(),
        }
    }

    #[test]
    fn page_numbering_groups_continuation_pages() {
        let pages = vec![
            page(1, "RELATORIO MEDICAO 1 Pagina 1 de 3"),
            page(2, "Pagina 2 de 3"),
            page(3, "Pagina 3 de 3"),
        ];
        let classes = vec![
            classification(1, "relatorio_medicao", 0.97),
            classification(2, "outro", 0.2),
            classification(3, "outro", 0.2),
        ];
        let documents = segment_pages(&pages, &classes).expect("segment");
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].page_numbers, vec![1, 2, 3]);
    }

    #[test]
    fn measurement_table_continuation_attaches() {
        let pages = vec![
            page(1, "BOLETIM DE MEDICAO CONTRATO N 02/2026 CONTRATADA LTDA"),
            page(2, "CONTRATADA LTDA CONTRATO N 02/2026 QUANT PRECO UNIT"),
        ];
        let classes = vec![
            classification(1, "boletim_medicao", 0.97),
            classification(2, "contrato", 0.72),
        ];
        let documents = segment_pages(&pages, &classes).expect("segment");
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].type_id, "boletim_medicao");
        assert_eq!(documents[0].page_numbers, vec![1, 2]);
    }

    #[test]
    fn real_order_title_starts_new_document() {
        let pages = vec![
            page(1, "BOLETIM DE MEDICAO CONTRATO N 02/2026 CONTRATADA LTDA"),
            page(2, "ORDEM DE COMPRA 869 / 2026 CONTRATO CT02/2026"),
        ];
        let classes = vec![
            classification(1, "boletim_medicao", 0.97),
            classification(2, "ordem_compra_servico", 0.97),
        ];
        let documents = segment_pages(&pages, &classes).expect("segment");
        let types: Vec<&str> = documents.iter().map(|doc| doc.type_id.as_str()).collect();
        assert_eq!(types, vec!["boletim_medicao", "ordem_compra_servico"]);
    }

    #[test]
    fn mismatched_lengths_are_an_error() {
        let pages = vec![page(1, "x")];
        assert!(segment_pages(&pages, &[]).is_err());
    }
}
