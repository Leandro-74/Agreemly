//! Document type catalog.
//!
//! Ported from the Python catalog (`src/agreemly/core/catalog/types.py`) and
//! extended with the physical folder layout used by the operator: documents
//! live in the convenio folder, either in a standard subfolder or at its
//! root, and files are named from an identifier plus the document label.
//! Patterns and identifiers are generic; no real data belongs here.

/// One document type in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentType {
    pub id: &'static str,
    pub label_pt: &'static str,
    /// Label used in file names (may differ from `label_pt`).
    pub file_label_pt: &'static str,
    /// Standard subfolder inside the convenio folder; `None` means the
    /// convenio root itself.
    pub folder_modelo: Option<&'static str>,
    pub required_fields: &'static [&'static str],
    /// Field whose value identifies the document in the file name.
    pub identifier_field: Option<&'static str>,
    pub beta: bool,
}

/// Convenio modalities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modality {
    pub id: &'static str,
    pub label_pt: &'static str,
}

pub const MODALITIES: &[Modality] = &[
    Modality {
        id: "transferencia_especial",
        label_pt: "Transferência Especial",
    },
    Modality {
        id: "emenda_impositiva",
        label_pt: "Emenda Impositiva",
    },
    Modality {
        id: "convenio_simplificado",
        label_pt: "Convênio Simplificado",
    },
    Modality {
        id: "fundo_a_fundo",
        label_pt: "Transferência Fundo a Fundo",
    },
    Modality {
        id: "outro",
        label_pt: "Outra modalidade",
    },
];

/// Standard subfolders created inside every convenio folder.
pub const CONVENIO_FOLDERS: &[&str] = &[
    "Boletins de Medição",
    "Comprovantes de Transferência",
    "Empenhos",
    "Fotos",
    "Guias de INSS",
    "Guias de IRRF",
    "Guias de ISS",
    "NFe - NFSe",
    "Notas de Despesa Extra Orçamentária",
    "Notas de Liquidação",
    "Ordens de Compra",
];

const fn doc(
    id: &'static str,
    label_pt: &'static str,
    file_label_pt: &'static str,
    folder_modelo: Option<&'static str>,
    required_fields: &'static [&'static str],
    identifier_field: Option<&'static str>,
    beta: bool,
) -> DocumentType {
    DocumentType {
        id,
        label_pt,
        file_label_pt,
        folder_modelo,
        required_fields,
        identifier_field,
        beta,
    }
}

pub const DOCUMENT_TYPES: &[DocumentType] = &[
    doc(
        "nota_liquidacao",
        "Nota de Liquidação",
        "Nota de Liquidação",
        Some("Notas de Liquidação"),
        &["numero", "data", "empenho", "valor_liquido"],
        Some("numero"),
        false,
    ),
    doc(
        "nota_empenho",
        "Nota de Empenho",
        "Nota de Empenho",
        Some("Empenhos"),
        &["numero", "data", "valor"],
        Some("numero"),
        false,
    ),
    doc(
        "nota_anulacao_empenho",
        "Nota de Anulação de Empenho",
        "Nota de Anulação de Empenho",
        Some("Empenhos"),
        &["numero", "data", "empenho"],
        Some("numero"),
        false,
    ),
    doc(
        "nfe",
        "NFe",
        "Nota Fiscal Eletrônica",
        Some("NFe - NFSe"),
        &["chave_acesso", "numero", "data_emissao", "valor_total"],
        Some("numero"),
        false,
    ),
    doc(
        "nfse",
        "NFSe",
        "Nota Fiscal de Serviço Eletrônica",
        Some("NFe - NFSe"),
        &["numero", "data_emissao", "valor_total"],
        Some("numero"),
        false,
    ),
    doc(
        "cartao_cnpj",
        "Cartão CNPJ",
        "Cartão CNPJ",
        None,
        &["cnpj"],
        Some("cnpj"),
        false,
    ),
    doc(
        "ordem_compra_servico",
        "Ordem de Compra/Serviço",
        "Ordem de Compra",
        Some("Ordens de Compra"),
        &["numero", "data"],
        Some("numero"),
        false,
    ),
    doc(
        "solicitacao_compra_servico",
        "Solicitação de Compra/Serviço",
        "Solicitação de Compra/Serviço",
        None,
        &[],
        Some("numero"),
        false,
    ),
    doc(
        "nota_despesa_extra",
        "Nota de Despesa Extra Orçamentária",
        "Nota de Despesa Extra Orçamentária",
        Some("Notas de Despesa Extra Orçamentária"),
        &["numero", "data", "valor"],
        Some("numero"),
        false,
    ),
    doc(
        "guia_iss",
        "Guia de ISS",
        "Guia de ISS",
        Some("Guias de ISS"),
        &["valor"],
        Some("referencia"),
        true,
    ),
    doc(
        "guia_irrf",
        "Guia de IRRF",
        "Guia de IRRF",
        Some("Guias de IRRF"),
        &["valor"],
        Some("referencia"),
        true,
    ),
    doc(
        "guia_inss",
        "Guia de INSS",
        "Guia de INSS",
        Some("Guias de INSS"),
        &["valor"],
        Some("codigo"),
        true,
    ),
    doc(
        "relatorio_medicao",
        "Relatório de Medição",
        "Relatório de Medição",
        None,
        &["contrato"],
        Some("numero"),
        false,
    ),
    doc(
        "boletim_medicao",
        "Boletim de Medição",
        "Boletim de Medição",
        Some("Boletins de Medição"),
        &["contrato", "valor"],
        Some("numero"),
        false,
    ),
    doc(
        "comprovante_pagamento",
        "Comprovante de Pagamento",
        "Comprovante de Transferência",
        Some("Comprovantes de Transferência"),
        &["data", "valor"],
        Some("codigo"),
        false,
    ),
    doc(
        "contrato",
        "Contrato",
        "Contrato",
        None,
        &["numero", "data"],
        Some("numero"),
        false,
    ),
    doc(
        "aditivo",
        "Aditivo/Reajuste",
        "Aditivo",
        None,
        &["numero", "data"],
        Some("numero"),
        true,
    ),
    doc(
        "licitacao",
        "Licitação",
        "Licitação",
        None,
        &[],
        Some("numero"),
        false,
    ),
    doc(
        "art_crt",
        "ART/CRT",
        "ART/CRT",
        None,
        &[],
        Some("numero"),
        true,
    ),
    doc(
        "plano_trabalho",
        "Plano de Trabalho",
        "Plano de Trabalho",
        None,
        &[],
        Some("numero"),
        true,
    ),
    doc("fotos", "Fotos", "Fotos", Some("Fotos"), &[], None, false),
    doc(
        "outro",
        "Outro/Indefinido",
        "Documento",
        None,
        &[],
        Some("numero"),
        false,
    ),
];

/// Looks up a document type by stable id.
pub fn get_type(id: &str) -> Option<&'static DocumentType> {
    DOCUMENT_TYPES.iter().find(|doc_type| doc_type.id == id)
}

/// Whether an id belongs to the modality catalog.
#[must_use]
pub fn is_valid_modality(id: &str) -> bool {
    MODALITIES.iter().any(|modality| modality.id == id)
}

pub fn modality_label(id: &str) -> &'static str {
    MODALITIES
        .iter()
        .find(|modality| modality.id == id)
        .map_or("Outra modalidade", |modality| modality.label_pt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_has_unique_ids_covering_all_types() {
        assert_eq!(DOCUMENT_TYPES.len(), 22);
        let ids: HashSet<&str> = DOCUMENT_TYPES.iter().map(|doc_type| doc_type.id).collect();
        assert_eq!(ids.len(), DOCUMENT_TYPES.len());
    }

    #[test]
    fn modelo_folders_are_consistent() {
        for doc_type in DOCUMENT_TYPES {
            if let Some(folder) = doc_type.folder_modelo {
                assert!(
                    CONVENIO_FOLDERS.contains(&folder),
                    "{} -> {folder}",
                    doc_type.id
                );
            }
        }
        assert_eq!(CONVENIO_FOLDERS.len(), 11);
    }

    #[test]
    fn empenho_maps_to_empenhos_folder() {
        let empenho = get_type("nota_empenho").expect("empenho type");
        assert_eq!(empenho.folder_modelo, Some("Empenhos"));
        assert_eq!(empenho.identifier_field, Some("numero"));
        assert_eq!(empenho.required_fields, &["numero", "data", "valor"]);
        assert!(!empenho.beta);
    }
}
