"""Page-level document classification."""

from __future__ import annotations

import re
import unicodedata
from dataclasses import dataclass

from agreemly.core.catalog.types import DOCUMENT_TYPES, DocumentType, get_type
from agreemly.core.models import PageClassification


def normalize(text: str) -> str:
    text = unicodedata.normalize("NFKD", text)
    text = "".join(char for char in text if not unicodedata.combining(char))
    text = text.lower()
    text = re.sub(r"[ \t]+", " ", text)
    return text


@dataclass(slots=True)
class ScoredType:
    type_id: str
    score: int
    reasons: list[str]


def _matches(pattern: str, text: str) -> bool:
    try:
        return re.search(pattern, text) is not None
    except re.error:
        return pattern in text


def score_types(text: str) -> list[ScoredType]:
    normalized = normalize(text)
    lines = [line.strip() for line in normalized.splitlines() if line.strip()]
    head = "\n".join(lines[:30])
    full = "\n".join(lines)
    scored: list[ScoredType] = []
    for document_type in DOCUMENT_TYPES:
        if document_type.id == "outro":
            continue
        score = 0
        reasons: list[str] = []
        for pattern in document_type.title_patterns:
            if _matches(pattern, head):
                score += 30
                reasons.append(f"title:{pattern}")
            elif _matches(pattern, full):
                score += 4
                reasons.append(f"body-title:{pattern}")
        for pattern in document_type.body_patterns:
            if _matches(pattern, full):
                score += 3
                reasons.append(f"body:{pattern}")
        if document_type.priority:
            score += document_type.priority // 10
        if score:
            scored.append(ScoredType(document_type.id, score, reasons))

    # Disambiguate forms that share field labels.
    scores = {item.type_id: item for item in scored}
    if "nota de liquidacao" in head and "nota_liquidacao" in scores:
        scores["nota_liquidacao"].score += 20
        if "nota_empenho" in scores:
            scores["nota_empenho"].score = max(0, scores["nota_empenho"].score - 12)
    if "nota de despesa" in head and "nota_despesa_extra" in scores:
        scores["nota_despesa_extra"].score += 20
        for guia in ("guia_iss", "guia_irrf", "guia_inss"):
            if guia in scores:
                scores[guia].score = max(0, scores[guia].score - 10)
    if re.search(r"ordem de (?:compra|servico)\s+n?[º°]?\s*\d", head) and "ordem_compra_servico" in scores:
        scores["ordem_compra_servico"].score += 30
        if "licitacao" in scores:
            scores["licitacao"].score = max(0, scores["licitacao"].score - 40)
    if "relatorio fotografico" in head and "fotos" in scores:
        scores["fotos"].score += 25
        for medicao in ("relatorio_medicao", "boletim_medicao"):
            if medicao in scores:
                scores[medicao].score = max(0, scores[medicao].score - 12)
    if (
        "solicitacao de fornecimento" in head or "solicitacao de compras" in head or "solicitacao de compra" in head
    ) and "solicitacao_compra_servico" in scores:
        scores["solicitacao_compra_servico"].score += 35
        for other in ("licitacao", "aditivo", "contrato"):
            if other in scores:
                scores[other].score = max(0, scores[other].score - 30)
    if "termo aditivo" in head and "aditivo" in scores:
        scores["aditivo"].score += 30
        for other in ("licitacao", "contrato", "medicao", "relatorio_medicao"):
            if other in scores:
                scores[other].score = max(0, scores[other].score - 20)
    if "processo licitatorio" in head and ("termo aditivo" in full or "do aditivo" in full) and "aditivo" in scores:
        scores["aditivo"].score += 25
        for other in ("licitacao", "contrato", "medicao", "relatorio_medicao"):
            if other in scores:
                scores[other].score = max(0, scores[other].score - 25)
    if ("recibo do pagador" in head or "recibo do pagad" in head) and "comprovante_pagamento" in scores:
        scores["comprovante_pagamento"].score += 30
        for guia in ("guia_iss", "guia_irrf", "guia_inss"):
            if guia in scores:
                scores[guia].score = max(0, scores[guia].score - 25)
    if "cadastro nacional da pessoa juridica" in head and "cartao_cnpj" in scores:
        scores["cartao_cnpj"].score += 40
        if "comprovante_pagamento" in scores:
            scores["comprovante_pagamento"].score = max(0, scores["comprovante_pagamento"].score - 40)
    if ("relatorio de medicao" in head or "relatorio medicao" in head) and "relatorio_medicao" in scores:
        scores["relatorio_medicao"].score += 35
        for other in ("contrato", "fotos", "boletim_medicao"):
            if other in scores:
                scores[other].score = max(0, scores[other].score - 20)
    if ("danfe" in head or "documento auxiliar da nota fiscal eletronica" in head) and "nfe" in scores:
        scores["nfe"].score += 25
        if "nfse" in scores:
            scores["nfse"].score = max(0, scores["nfse"].score - 20)
    if ("nfs-e" in head or "danfse" in head or "nota fiscal de servico" in head) and "nfse" in scores:
        scores["nfse"].score += 25
        if "nfe" in scores:
            scores["nfe"].score = max(0, scores["nfe"].score - 25)
    if "contrato administrativo" in head and "contrato" in scores and "relatorio medicao" not in head:
        scores["contrato"].score += 20
    return sorted(scored, key=lambda item: item.score, reverse=True)


def confidence_for(scored: list[ScoredType]) -> float:
    if not scored or scored[0].score < 8:
        return 0.2
    top = scored[0].score
    second = scored[1].score if len(scored) > 1 else 0
    if top >= 45 and second <= top * 0.65:
        return 0.97
    if top >= 30 and second <= top * 0.8:
        return 0.9
    if top >= 15:
        return 0.72
    return 0.45


def classify_text(text: str) -> PageClassification:
    scored = score_types(text)
    if not scored or scored[0].score < 8:
        return PageClassification(
            page_number=0,
            type_id="outro",
            confidence=0.2,
            scores={item.type_id: item.score for item in scored},
            reasons=["no strong signature"],
        )
    best = scored[0]
    return PageClassification(
        page_number=0,
        type_id=best.type_id,
        confidence=confidence_for(scored),
        scores={item.type_id: item.score for item in scored},
        reasons=best.reasons,
    )


def classify_page(
    text: str,
    *,
    page_number: int = 0,
    text_chars: int | None = None,
    image_count: int = 0,
    is_blank: bool = False,
) -> PageClassification:
    chars = len(text.strip()) if text_chars is None else text_chars
    if is_blank:
        return PageClassification(page_number, "outro", 0.1, {}, ["blank page"])
    if chars < 80 and image_count > 0:
        return PageClassification(page_number, "fotos", 0.45, {}, ["image-only page"])
    result = classify_text(text)
    result.page_number = page_number
    return result


def continuation_score(text: str, type_id: str) -> int:
    document_type: DocumentType = get_type(type_id)
    normalized = normalize(text)
    return sum(1 for pattern in document_type.continuation_patterns if _matches(pattern, normalized))
