//! Page-level document classification.
//!
//! Ported from the Python catalog registry on `main`
//! (`core/catalog/registry.py` + `types.py`): every catalog type scores
//! against recognized page text (title patterns weigh more in the first
//! 30 non-empty lines than in the body, body patterns weigh less, plus
//! a small priority term), then a fixed disambiguation pass adjusts
//! forms that share field labels. Patterns are generic Portuguese
//! administrative phrases; no real data belongs here.
//!
//! The Python patterns are mostly plain substrings. The few regex
//! shapes (`\bword\b`, `ordem de compra\s+\d`, `nfs-?e`, escaped dots)
//! are matched by the small dedicated matchers below instead of a
//! regex engine dependency.

use std::collections::BTreeMap;

use crate::extract::normalize;

/// Classification of one page: best type, confidence and raw scores.
#[derive(Debug, Clone, PartialEq)]
pub struct PageClassification {
    pub page_number: usize,
    pub type_id: String,
    pub confidence: f64,
    pub scores: BTreeMap<String, i32>,
}

struct TypePatterns {
    id: &'static str,
    title: &'static [&'static str],
    body: &'static [&'static str],
    continuation: &'static [&'static str],
    priority: i32,
}

const TYPE_PATTERNS: &[TypePatterns] = &[
    TypePatterns {
        id: "nota_liquidacao",
        title: &["nota de liquidacao", "liquidacao de despesa"],
        body: &["valor liquidado", "dados do empenho", "documentos fiscais"],
        continuation: &["valor liquidado", "dados do empenho"],
        priority: 20,
    },
    TypePatterns {
        id: "nota_empenho",
        title: &["nota de empenho"],
        body: &["valor do empenho", "credor", "dotacao"],
        continuation: &["valor do empenho"],
        priority: 18,
    },
    TypePatterns {
        id: "nota_anulacao_empenho",
        title: &["nota de anulacao de empenho", "anulacao de empenho"],
        body: &["numero do empenho", "data do empenho", "data estorno"],
        continuation: &[],
        priority: 17,
    },
    TypePatterns {
        id: "nfe",
        title: &["documento auxiliar da nota fiscal eletronica", "danfe"],
        body: &[
            "valor total da nota fiscal",
            "emitente",
            "destinatario",
            "chave de acesso",
        ],
        continuation: &[],
        priority: 16,
    },
    TypePatterns {
        id: "nfse",
        title: &[
            "nota fiscal de servico eletronica",
            "nota fiscal de servico",
            "nfs-?e",
            "danfse",
        ],
        body: &[
            "prestador de servicos",
            "tomador de servicos",
            "valor total",
        ],
        continuation: &[],
        priority: 16,
    },
    TypePatterns {
        id: "cartao_cnpj",
        title: &[
            "comprovante de inscricao e de situacao cadastral",
            "cadastro nacional da pessoa juridica",
        ],
        body: &[
            "numero de inscricao",
            "situacao cadastral",
            "nome empresarial",
        ],
        continuation: &[],
        priority: 19,
    },
    TypePatterns {
        id: "ordem_compra_servico",
        title: &[
            r"ordem de compra\s+\d",
            r"ordem de servico\s+n?[º°]?\s*\d",
            r"ordem de servico\s+\d",
        ],
        body: &[
            "dotacao orcamentaria",
            "informacoes do fornecedor",
            "finalidade",
        ],
        continuation: &[
            "dados da entrega",
            "prazo entrega",
            "cond\\. pgto",
            "autorizo",
        ],
        priority: 14,
    },
    TypePatterns {
        id: "nota_despesa_extra",
        title: &["nota de despesa", "extra orcamentaria"],
        body: &["destin\\. recursos", "retencao", "valor nota"],
        continuation: &[],
        priority: 15,
    },
    TypePatterns {
        id: "guia_iss",
        title: &["guia de iss", "issqn", "imposto sobre servicos"],
        body: &[r"\biss\b", "valor", "competencia"],
        continuation: &[],
        priority: 12,
    },
    TypePatterns {
        id: "guia_irrf",
        title: &["guia de irrf", "imposto de renda retido", r"\birrf\b"],
        body: &["rendimento", "valor", "competencia"],
        continuation: &[],
        priority: 12,
    },
    TypePatterns {
        id: "guia_inss",
        title: &["guia de inss", "previdencia social", r"\bgps\b"],
        body: &[r"\binss\b", "valor", "competencia"],
        continuation: &[],
        priority: 12,
    },
    TypePatterns {
        id: "relatorio_medicao",
        title: &["relatorio de medicao", "relatorio medicao"],
        body: &["medicao", "contrato", "relatorio fotografico"],
        continuation: &["contratada", "contrato n", "relatorio fotografico"],
        priority: 14,
    },
    TypePatterns {
        id: "boletim_medicao",
        title: &["boletim de medicao"],
        body: &["valor da medicao", "acumulado", "saldo", "contratada"],
        continuation: &["contratada", "contrato n", "quant", "preco unit"],
        priority: 15,
    },
    TypePatterns {
        id: "comprovante_pagamento",
        title: &[
            "comprovante",
            "recibo do pagador",
            "recibo do pagad",
            "comprovante de pagamento",
            "pix",
            r"\bted\b",
            "transferencia bancaria",
        ],
        body: &["pagador", "beneficiario", "valor", "autenticacao"],
        continuation: &[],
        priority: 10,
    },
    TypePatterns {
        id: "contrato",
        title: &["contrato administrativo", "contrato n"],
        body: &["contratante", "contratada", "objeto", "clausula"],
        continuation: &["clausula", "contratante", "contratada"],
        priority: 11,
    },
    TypePatterns {
        id: "aditivo",
        title: &["termo aditivo", "aditivo contratual", "reajuste"],
        body: &["contrato", "clausula", "valor", "paragrafo segundo"],
        continuation: &["clausula", "contratante", "contratada"],
        priority: 11,
    },
    TypePatterns {
        id: "licitacao",
        title: &["licitacao", "edital", "pregao", "concorrencia"],
        body: &["processo", "objeto", "modalidade"],
        continuation: &["processo", "objeto", "anexo"],
        priority: 8,
    },
    TypePatterns {
        id: "art_crt",
        title: &[r"\bart\b", r"\bcrt\b", "crea", "responsabilidade tecnica"],
        body: &["responsavel tecnico", "obra", "contrato"],
        continuation: &[],
        priority: 7,
    },
    TypePatterns {
        id: "plano_trabalho",
        title: &["plano de trabalho"],
        body: &["meta", "objetivo", "cronograma"],
        continuation: &[],
        priority: 7,
    },
    TypePatterns {
        id: "solicitacao_compra_servico",
        title: &[
            "solicitacao de fornecimento",
            "solicitacao de compras",
            "solicitacao de compra",
            "solicitacao de servicos",
            "requisicao",
        ],
        body: &["fornecedor", "quantidade", "objeto"],
        continuation: &[],
        priority: 9,
    },
    TypePatterns {
        id: "fotos",
        title: &["relatorio fotografico", "fotografia", "fotos"],
        body: &[],
        continuation: &[],
        priority: 5,
    },
];

fn patterns_for(type_id: &str) -> Option<&'static TypePatterns> {
    TYPE_PATTERNS.iter().find(|entry| entry.id == type_id)
}

/// Title patterns of one catalog type (empty for `outro`/unknown).
pub(crate) fn title_patterns(type_id: &str) -> &'static [&'static str] {
    patterns_for(type_id).map_or(&[], |entry| entry.title)
}

/// Classification normalization: accent-folded lowercase with runs of
/// blanks collapsed per line (mirrors the Python `normalize`).
pub(crate) fn classify_normalize(text: &str) -> String {
    normalize(text)
        .lines()
        .map(|line| {
            let mut out = String::with_capacity(line.len());
            let mut in_blank = false;
            for ch in line.chars() {
                let blank = ch == ' ' || ch == '\t';
                if blank && in_blank {
                    continue;
                }
                in_blank = blank;
                out.push(ch);
            }
            out
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn contains_word(text: &str, word: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = word.chars().collect();
    if needle.is_empty() || needle.len() > chars.len() {
        return false;
    }
    (0..=chars.len() - needle.len()).any(|start| {
        chars[start..start + needle.len()] == needle[..]
            && (start == 0 || !chars[start - 1].is_alphanumeric())
            && (start + needle.len() == chars.len()
                || !chars[start + needle.len()].is_alphanumeric())
    })
}

pub(crate) fn ordem_digit(text: &str, prefix: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = prefix.chars().collect();
    (0..chars.len().saturating_sub(needle.len())).any(|start| {
        if chars[start..start + needle.len()] != needle[..] {
            return false;
        }
        let mut i = start + needle.len();
        let mut saw_space = false;
        while i < chars.len() && chars[i].is_whitespace() {
            saw_space = true;
            i += 1;
        }
        saw_space && i < chars.len() && chars[i].is_ascii_digit()
    })
}

/// Matches `ordem de servico` followed by an optional `n` and ordinal
/// sign and a number, as in the Python regex (the ordinal masculine
/// sign normalizes to `o` in our accent folding).
pub(crate) fn ordem_servico_title(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = "ordem de servico".chars().collect();
    (0..chars.len().saturating_sub(needle.len())).any(|start| {
        if chars[start..start + needle.len()] != needle[..] {
            return false;
        }
        let mut i = start + needle.len();
        let mut saw_space = false;
        while i < chars.len() && chars[i].is_whitespace() {
            saw_space = true;
            i += 1;
        }
        if !saw_space {
            return false;
        }
        if i < chars.len() && chars[i] == 'n' {
            i += 1;
        }
        if i < chars.len() && matches!(chars[i], 'o' | '°') {
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i < chars.len() && chars[i].is_ascii_digit()
    })
}

/// Matches one catalog pattern against normalized text.
pub(crate) fn pattern_matches(pattern: &str, text: &str) -> bool {
    if let Some(word) = pattern
        .strip_prefix(r"\b")
        .and_then(|rest| rest.strip_suffix(r"\b"))
    {
        return contains_word(text, word);
    }
    match pattern {
        "nfs-?e" => text.contains("nfse") || text.contains("nfs-e"),
        r"ordem de compra\s+\d" => ordem_digit(text, "ordem de compra"),
        r"ordem de servico\s+\d" => ordem_digit(text, "ordem de servico"),
        r"ordem de servico\s+n?[º°]?\s*\d" => ordem_servico_title(text),
        _ => text.contains(&pattern.replace(r"\.", ".")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScoredType {
    type_id: &'static str,
    score: i32,
}

fn adjust(scores: &mut Vec<ScoredType>, head: &str, full: &str) {
    let bump = |scores: &mut Vec<ScoredType>, id: &str, delta: i32| {
        if let Some(item) = scores.iter_mut().find(|item| item.type_id == id) {
            item.score = (item.score + delta).max(0);
        }
    };
    let cut = |scores: &mut Vec<ScoredType>, id: &str, delta: i32| {
        if let Some(item) = scores.iter_mut().find(|item| item.type_id == id) {
            item.score = (item.score - delta).max(0);
        }
    };
    if head.contains("nota de liquidacao") {
        bump(scores, "nota_liquidacao", 20);
        cut(scores, "nota_empenho", 12);
    }
    if head.contains("nota de despesa") {
        bump(scores, "nota_despesa_extra", 20);
        for guia in ["guia_iss", "guia_irrf", "guia_inss"] {
            cut(scores, guia, 10);
        }
    }
    if (ordem_digit(head, "ordem de compra") || ordem_servico_title(head))
        && scores
            .iter()
            .any(|item| item.type_id == "ordem_compra_servico")
    {
        bump(scores, "ordem_compra_servico", 30);
        cut(scores, "licitacao", 40);
    }
    if head.contains("relatorio fotografico") {
        bump(scores, "fotos", 25);
        cut(scores, "relatorio_medicao", 12);
        cut(scores, "boletim_medicao", 12);
    }
    if head.contains("solicitacao de fornecimento")
        || head.contains("solicitacao de compras")
        || head.contains("solicitacao de compra")
    {
        bump(scores, "solicitacao_compra_servico", 35);
        for other in ["licitacao", "aditivo", "contrato"] {
            cut(scores, other, 30);
        }
    }
    if head.contains("termo aditivo") {
        bump(scores, "aditivo", 30);
        for other in ["licitacao", "contrato", "medicao", "relatorio_medicao"] {
            cut(scores, other, 20);
        }
    }
    if head.contains("processo licitatorio")
        && (full.contains("termo aditivo") || full.contains("do aditivo"))
    {
        bump(scores, "aditivo", 25);
        for other in ["licitacao", "contrato", "medicao", "relatorio_medicao"] {
            cut(scores, other, 25);
        }
    }
    if (head.contains("recibo do pagador") || head.contains("recibo do pagad"))
        && scores
            .iter()
            .any(|item| item.type_id == "comprovante_pagamento")
    {
        bump(scores, "comprovante_pagamento", 30);
        for guia in ["guia_iss", "guia_irrf", "guia_inss"] {
            cut(scores, guia, 25);
        }
    }
    if head.contains("cadastro nacional da pessoa juridica") {
        bump(scores, "cartao_cnpj", 40);
        cut(scores, "comprovante_pagamento", 40);
    }
    if (head.contains("relatorio de medicao") || head.contains("relatorio medicao"))
        && scores
            .iter()
            .any(|item| item.type_id == "relatorio_medicao")
    {
        bump(scores, "relatorio_medicao", 35);
        for other in ["contrato", "fotos", "boletim_medicao"] {
            cut(scores, other, 20);
        }
    }
    if (head.contains("danfe") || head.contains("documento auxiliar da nota fiscal eletronica"))
        && scores.iter().any(|item| item.type_id == "nfe")
    {
        bump(scores, "nfe", 25);
        cut(scores, "nfse", 20);
    }
    if (head.contains("nfs-e")
        || head.contains("danfse")
        || head.contains("nota fiscal de servico"))
        && scores.iter().any(|item| item.type_id == "nfse")
    {
        bump(scores, "nfse", 25);
        cut(scores, "nfe", 25);
    }
    if head.contains("contrato administrativo")
        && scores.iter().any(|item| item.type_id == "contrato")
        && !head.contains("relatorio medicao")
    {
        bump(scores, "contrato", 20);
    }
}

fn score_types(text: &str) -> Vec<ScoredType> {
    let normalized = classify_normalize(text);
    let lines: Vec<&str> = normalized
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let head = lines
        .iter()
        .take(30)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let full = lines.join("\n");
    let mut scored: Vec<ScoredType> = Vec::new();
    for entry in TYPE_PATTERNS {
        let mut score = 0_i32;
        for pattern in entry.title {
            if pattern_matches(pattern, &head) {
                score += 30;
            } else if pattern_matches(pattern, &full) {
                score += 4;
            }
        }
        for pattern in entry.body {
            if pattern_matches(pattern, &full) {
                score += 3;
            }
        }
        score += entry.priority / 10;
        if score > 0 {
            scored.push(ScoredType {
                type_id: entry.id,
                score,
            });
        }
    }
    adjust(&mut scored, &head, &full);
    scored.sort_by_key(|item| std::cmp::Reverse(item.score));
    scored
}

fn confidence_for(scored: &[ScoredType]) -> f64 {
    let Some(top) = scored.first() else {
        return 0.2;
    };
    if top.score < 8 {
        return 0.2;
    }
    let second = scored.get(1).map_or(0, |item| item.score);
    #[allow(clippy::cast_precision_loss)]
    let top_f = f64::from(top.score);
    #[allow(clippy::cast_precision_loss)]
    let second_f = f64::from(second);
    if top.score >= 45 && second_f <= top_f * 0.65 {
        0.97
    } else if top.score >= 30 && second_f <= top_f * 0.8 {
        0.9
    } else if top.score >= 15 {
        0.72
    } else {
        0.45
    }
}

/// Classifies raw page text (page number left as 0).
#[must_use]
pub fn classify_text(text: &str) -> PageClassification {
    let scored = score_types(text);
    let scores: BTreeMap<String, i32> = scored
        .iter()
        .map(|item| (item.type_id.to_owned(), item.score))
        .collect();
    match scored.first() {
        Some(best) if best.score >= 8 => PageClassification {
            page_number: 0,
            type_id: best.type_id.to_owned(),
            confidence: confidence_for(&scored),
            scores,
        },
        _ => PageClassification {
            page_number: 0,
            type_id: "outro".to_owned(),
            confidence: 0.2,
            scores,
        },
    }
}

/// Classifies one page with its metadata, mirroring the Python
/// `classify_page`: blank pages are `outro`, short image-only pages
/// are `fotos`.
#[must_use]
pub fn classify_page(
    text: &str,
    page_number: usize,
    text_chars: Option<usize>,
    image_count: usize,
    is_blank: bool,
) -> PageClassification {
    let chars = text_chars.unwrap_or_else(|| text.trim().chars().count());
    if is_blank {
        return PageClassification {
            page_number,
            type_id: "outro".to_owned(),
            confidence: 0.1,
            scores: BTreeMap::new(),
        };
    }
    if chars < 80 && image_count > 0 {
        return PageClassification {
            page_number,
            type_id: "fotos".to_owned(),
            confidence: 0.45,
            scores: BTreeMap::new(),
        };
    }
    let mut result = classify_text(text);
    result.page_number = page_number;
    result
}

/// How strongly a page looks like a continuation of `type_id`.
#[must_use]
pub fn continuation_score(text: &str, type_id: &str) -> i32 {
    let Some(entry) = patterns_for(type_id) else {
        return 0;
    };
    let normalized = classify_normalize(text);
    entry
        .continuation
        .iter()
        .filter(|pattern| pattern_matches(pattern, &normalized))
        .count()
        .try_into()
        .unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fictitious synthetic layouts, generated for tests only.
    #[test]
    fn classifies_liquidacao_empenho_and_nfse_pages() {
        let liquidacao = "FUNDO MUNICIPAL DE TESTE\nNota de Liquidacao\nNumero:\n1234/2026\n\
            VALOR LIQUIDO:\n990,00\nValor do Empenho:\n1.000,00";
        let classified = classify_text(liquidacao);
        assert_eq!(classified.type_id, "nota_liquidacao");
        assert!(classified.confidence >= 0.9, "{}", classified.confidence);

        let empenho = "MUNICIPIO DE TESTE\nNOTA DE EMPENHO\n100-1/2026\nCredor:\n\
            FORNECEDOR TESTE LTDA\nVALOR DESTE EMPENHO:\n1.000,00";
        assert_eq!(classify_text(empenho).type_id, "nota_empenho");

        let nfse = "NFSe\nDANFSe v2.0\nNUMERO DA NFS-e\n55\nVALOR TOTAL DA NFS-e\nR$ 1.000,00";
        assert_eq!(classify_text(nfse).type_id, "nfse");
    }

    #[test]
    fn classifies_danfe_and_cartao_cnpj_pages() {
        let danfe = "DANFE\nCHAVE DE ACESSO\nValor Total da Nota Fiscal\n1.000,00\nEmitente\n\
            Destinatario";
        assert_eq!(classify_text(danfe).type_id, "nfe");

        let cartao = "Comprovante de Inscricao e de Situacao Cadastral\n\
            Cadastro Nacional da Pessoa Juridica\nNome Empresarial\nSituacao Cadastral";
        assert_eq!(classify_text(cartao).type_id, "cartao_cnpj");
    }

    #[test]
    fn blank_and_image_only_pages() {
        let blank = classify_page("", 1, Some(0), 0, true);
        assert_eq!(blank.type_id, "outro");
        assert_eq!(blank.confidence, 0.1);
        let photo = classify_page("", 2, Some(0), 3, false);
        assert_eq!(photo.type_id, "fotos");
        assert_eq!(photo.confidence, 0.45);
        let unknown = classify_page("texto generico qualquer", 3, None, 0, false);
        assert_eq!(unknown.type_id, "outro");
    }
}
