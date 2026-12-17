//! Identifier normalization and deterministic document linking.
//!
//! Ported from the Python pipeline on `main` (`core/link.py`): each
//! document proposal exposes typed identifiers (commitment, liquidation,
//! invoice, contract, process, CNPJ, amounts) normalized for matching,
//! and links are proposed only when those identifiers (or, for
//! receipts/charges, the amounts) line up deterministically. Links
//! never block cataloging; they are evidence for review.

use std::collections::{BTreeMap, BTreeSet};

use crate::extract::parse_brl;
use crate::ocr::FieldInput;

/// One typed identifier of a document, normalized for matching.
#[derive(Debug, Clone, PartialEq)]
pub struct IdentifierValue {
    pub scheme: String,
    pub raw_value: String,
    pub norm_value: String,
    pub confidence: f64,
}

/// A document taking part in linking: type plus its extracted fields.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkDocument {
    pub type_id: String,
    pub fields: Vec<FieldInput>,
}

/// A proposed deterministic link between two documents (by index into
/// the proposals slice the caller supplied).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkProposal {
    pub source_index: usize,
    pub target_index: usize,
    pub relation: String,
    pub confidence: f64,
    pub evidence: String,
}

fn field_value<'a>(fields: &'a [FieldInput], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.value.as_str())
        .filter(|value| !value.is_empty())
}

fn norm_key(value: Option<&str>) -> Option<String> {
    value.map(|raw| {
        raw.chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '-'))
            .collect::<String>()
            .to_uppercase()
    })
}

fn norm_contract(value: Option<&str>) -> Option<String> {
    value
        .map(|raw| {
            raw.chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '/')
                .collect::<String>()
                .to_uppercase()
        })
        .filter(|cleaned| !cleaned.is_empty())
}

fn digits_only(value: &str) -> String {
    value.chars().filter(|ch| ch.is_ascii_digit()).collect()
}

/// Parses a normalized currency field value to cents for comparison.
fn amount_cents(fields: &[FieldInput], name: &str) -> Option<i128> {
    let raw = field_value(fields, name)?;
    let normalized = parse_brl(raw)?;
    let (units, frac) = normalized.split_once('.')?;
    let units: i128 = units.parse().ok()?;
    let frac: i128 = frac.parse().ok()?;
    Some(units * 100 + frac)
}

/// Builds the typed identifiers of one document proposal.
#[must_use]
pub fn build_identifiers(type_id: &str, fields: &[FieldInput]) -> Vec<IdentifierValue> {
    let mut found: Vec<IdentifierValue> = Vec::new();
    let mut add = |scheme: &str, raw: Option<&str>, norm: Option<String>| {
        let (Some(raw), Some(norm)) = (raw, norm) else {
            return;
        };
        if norm.is_empty()
            || found
                .iter()
                .any(|item| item.scheme == scheme && item.norm_value == norm)
        {
            return;
        }
        if let Some(field) = fields.iter().find(|field| field.value == raw) {
            found.push(IdentifierValue {
                scheme: scheme.to_owned(),
                raw_value: raw.to_owned(),
                norm_value: norm,
                confidence: field.confidence,
            });
        }
    };
    let numero = field_value(fields, "numero");
    let empenho = field_value(fields, "empenho");
    let liquidacao = field_value(fields, "liquidacao");
    let contrato = field_value(fields, "contrato");
    let processo =
        field_value(fields, "processo").or_else(|| field_value(fields, "processo_licitacao"));
    let fiscal = field_value(fields, "documento_fiscal_numero");
    let cnpj = field_value(fields, "cnpj");

    match type_id {
        "nota_liquidacao" => {
            add("liquidacao", numero, norm_key(numero));
            add("empenho", empenho, norm_key(empenho));
            add("documento_fiscal", fiscal, norm_key(fiscal));
        }
        "nota_empenho" => {
            let value = numero.or(empenho);
            add("empenho", value, norm_key(value));
        }
        "nota_anulacao_empenho" => {
            add("anulacao", numero, norm_key(numero));
            add("empenho", empenho, norm_key(empenho));
        }
        "nfe" => {
            let chave = field_value(fields, "chave_acesso");
            add("nfe", chave, norm_key(chave));
            add("documento_fiscal", numero, norm_key(numero));
        }
        "nfse" => {
            add("nfse", numero, norm_key(numero));
            add("documento_fiscal", numero, norm_key(numero));
        }
        "nota_despesa_extra" => {
            add("nde", numero, norm_key(numero));
            add("liquidacao", liquidacao, norm_key(liquidacao));
            add("empenho", empenho, norm_key(empenho));
            add("documento_fiscal", fiscal, norm_key(fiscal));
        }
        "ordem_compra_servico" => {
            add("ordem", numero, norm_key(numero));
        }
        "relatorio_medicao" | "boletim_medicao" => {
            let medicao = field_value(fields, "medicao");
            add("medicao", medicao, norm_key(medicao));
        }
        "contrato" => {
            add("contrato", numero, norm_contract(numero));
        }
        "guia_iss" | "guia_irrf" | "guia_inss" => {
            let codigo = field_value(fields, "codigo");
            add("guia", codigo, norm_key(codigo));
        }
        _ => {}
    }
    add("contrato", contrato, norm_contract(contrato));
    add("processo", processo, norm_key(processo));
    add("cnpj", cnpj, cnpj.map(digits_only));
    for name in [
        "cnpj_emitente",
        "cnpj_destinatario",
        "cnpj_prestador",
        "cnpj_tomador",
    ] {
        let value = field_value(fields, name);
        add("cnpj", value, value.map(digits_only));
    }
    found
}

fn ids_by_scheme(identifiers: &[IdentifierValue]) -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for identifier in identifiers {
        map.entry(identifier.scheme.clone())
            .or_default()
            .insert(identifier.norm_value.clone());
    }
    map
}

fn shared(
    source: &BTreeMap<String, BTreeSet<String>>,
    target: &BTreeMap<String, BTreeSet<String>>,
    scheme: &str,
) -> bool {
    let (Some(source_ids), Some(target_ids)) = (source.get(scheme), target.get(scheme)) else {
        return false;
    };
    source_ids.iter().any(|item| target_ids.contains(item))
}

fn amount_any(fields: &[FieldInput], names: &[&str]) -> Option<i128> {
    names.iter().find_map(|name| amount_cents(fields, name))
}

/// Proposes deterministic links between document proposals.
#[must_use]
pub fn build_links(documents: &[LinkDocument]) -> Vec<LinkProposal> {
    let identifiers: Vec<Vec<IdentifierValue>> = documents
        .iter()
        .map(|doc| build_identifiers(&doc.type_id, &doc.fields))
        .collect();
    let ids: Vec<BTreeMap<String, BTreeSet<String>>> =
        identifiers.iter().map(|list| ids_by_scheme(list)).collect();

    let mut links: Vec<LinkProposal> = Vec::new();
    let mut seen: BTreeSet<(usize, usize, String)> = BTreeSet::new();
    let mut add =
        |source: usize, target: usize, relation: &str, confidence: f64, evidence: &str| {
            if source == target {
                return;
            }
            let key = (source, target, relation.to_owned());
            if seen.insert(key) {
                links.push(LinkProposal {
                    source_index: source,
                    target_index: target,
                    relation: relation.to_owned(),
                    confidence,
                    evidence: evidence.to_owned(),
                });
            }
        };

    for (source_index, source) in documents.iter().enumerate() {
        for (target_index, target) in documents.iter().enumerate() {
            if source_index == target_index {
                continue;
            }
            let source_ids = &ids[source_index];
            let target_ids = &ids[target_index];

            if shared(source_ids, target_ids, "empenho") && target.type_id == "nota_empenho" {
                add(
                    source_index,
                    target_index,
                    "refers_to_commitment",
                    0.98,
                    "shared commitment number",
                );
            }
            if source.type_id == "nota_liquidacao"
                && matches!(target.type_id.as_str(), "nfe" | "nfse")
                && shared(source_ids, target_ids, "documento_fiscal")
            {
                add(
                    source_index,
                    target_index,
                    "refers_to_invoice",
                    0.96,
                    "invoice number in liquidation note",
                );
            }
            if source.type_id == "nota_despesa_extra" {
                if shared(source_ids, target_ids, "liquidacao")
                    && target.type_id == "nota_liquidacao"
                {
                    add(
                        source_index,
                        target_index,
                        "refers_to_liquidation",
                        0.98,
                        "liquidation number in extra expense note",
                    );
                }
                if shared(source_ids, target_ids, "empenho") && target.type_id == "nota_empenho" {
                    add(
                        source_index,
                        target_index,
                        "refers_to_commitment",
                        0.97,
                        "commitment number in extra expense note",
                    );
                }
                if shared(source_ids, target_ids, "documento_fiscal")
                    && matches!(target.type_id.as_str(), "nfe" | "nfse")
                {
                    add(
                        source_index,
                        target_index,
                        "refers_to_invoice",
                        0.95,
                        "invoice number in extra expense note",
                    );
                }
            }
            if matches!(
                source.type_id.as_str(),
                "ordem_compra_servico"
                    | "relatorio_medicao"
                    | "boletim_medicao"
                    | "nota_liquidacao"
            ) && shared(source_ids, target_ids, "contrato")
                && matches!(target.type_id.as_str(), "contrato" | "aditivo")
            {
                add(
                    source_index,
                    target_index,
                    "refers_to_contract",
                    0.93,
                    "shared contract number",
                );
            }
            if source.type_id == "nota_anulacao_empenho"
                && target.type_id == "nota_empenho"
                && shared(source_ids, target_ids, "empenho")
            {
                add(
                    source_index,
                    target_index,
                    "refers_to_commitment",
                    0.98,
                    "commitment number in cancellation note",
                );
            }
            if source.type_id == "nota_liquidacao"
                && target.type_id == "nota_empenho"
                && shared(source_ids, target_ids, "empenho")
            {
                add(
                    source_index,
                    target_index,
                    "refers_to_commitment",
                    0.98,
                    "commitment number in liquidation note",
                );
            }
            if matches!(
                source.type_id.as_str(),
                "comprovante_pagamento" | "guia_iss" | "guia_irrf" | "guia_inss"
            ) && matches!(
                target.type_id.as_str(),
                "nota_liquidacao"
                    | "nota_despesa_extra"
                    | "nfe"
                    | "nfse"
                    | "guia_iss"
                    | "guia_irrf"
                    | "guia_inss"
            ) {
                let source_amount =
                    amount_any(&source.fields, &["valor", "valor_liquido", "valor_total"]);
                let target_amount = amount_any(
                    &target.fields,
                    &["valor", "valor_liquido", "valor_total", "valor_retido"],
                );
                if let (Some(source_amount), Some(target_amount)) = (source_amount, target_amount)
                    && (source_amount - target_amount).abs() <= 2
                {
                    let relation = if source.type_id == "comprovante_pagamento" {
                        "pays"
                    } else {
                        "refers_to_charge"
                    };
                    add(
                        source_index,
                        target_index,
                        relation,
                        0.82,
                        "same amount within the block",
                    );
                }
            }
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fictitious synthetic values, generated for tests only (mirrors
    // the Python link test on `main`).
    fn doc(type_id: &str, fields: &[(&str, &str)]) -> LinkDocument {
        LinkDocument {
            type_id: type_id.to_owned(),
            fields: fields
                .iter()
                .map(|(name, value)| FieldInput {
                    name: (*name).to_owned(),
                    value: (*value).to_owned(),
                    source: "fake".to_owned(),
                    confidence: 0.95,
                })
                .collect(),
        }
    }

    #[test]
    fn links_between_synthetic_documents() {
        let municipality = crate::ocr::test_support::cnpj_from_base("112223330001");
        let documents = vec![
            doc(
                "nota_liquidacao",
                &[
                    ("numero", "1234/2026"),
                    ("empenho", "100-1/2026"),
                    ("documento_fiscal_numero", "55"),
                    ("valor_liquido", "990.00"),
                    ("cnpj", municipality.as_str()),
                ],
            ),
            doc("nota_empenho", &[("numero", "100-1/2026")]),
            doc("nfse", &[("numero", "55")]),
            doc(
                "nota_despesa_extra",
                &[
                    ("numero", "10/2026"),
                    ("liquidacao", "1234/2026"),
                    ("valor", "10.00"),
                ],
            ),
            doc(
                "comprovante_pagamento",
                &[("valor", "990.00"), ("data", "2026-01-20")],
            ),
        ];
        let links = build_links(&documents);
        let relations: BTreeSet<(&str, &str, &str)> = links
            .iter()
            .map(|link| {
                (
                    documents[link.source_index].type_id.as_str(),
                    documents[link.target_index].type_id.as_str(),
                    link.relation.as_str(),
                )
            })
            .collect();
        assert!(
            relations.contains(&("nota_liquidacao", "nota_empenho", "refers_to_commitment")),
            "{relations:?}"
        );
        assert!(
            relations.contains(&("nota_liquidacao", "nfse", "refers_to_invoice")),
            "{relations:?}"
        );
        assert!(
            relations.contains(&(
                "nota_despesa_extra",
                "nota_liquidacao",
                "refers_to_liquidation"
            )),
            "{relations:?}"
        );
        assert!(
            relations.contains(&("comprovante_pagamento", "nota_liquidacao", "pays")),
            "{relations:?}"
        );
    }
}
