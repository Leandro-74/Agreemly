"""Page grouping into document proposals."""

from __future__ import annotations

import re

from agreemly.core.catalog.registry import continuation_score, normalize
from agreemly.core.catalog.types import get_type
from agreemly.core.models import DocumentProposal, PageClassification, PageInfo

CONTINUATION_FRIENDLY = {
    "contrato",
    "aditivo",
    "relatorio_medicao",
    "boletim_medicao",
    "ordem_compra_servico",
    "licitacao",
    "plano_trabalho",
    "fotos",
    "outro",
}

STRONG_TITLES = (
    "ordem de compra",
    "ordem de servico",
    "nota de liquidacao",
    "nota de empenho",
    "nota de despesa",
    "danfe",
    "nfs-e",
    "danfse",
    "boletim de medicao",
    "relatorio medicao",
    "relatorio de medicao",
)


def _has_title(text: str, type_id: str) -> bool:
    document_type = get_type(type_id)
    normalized = normalize(text)
    return any(pattern in normalized for pattern in document_type.title_patterns)


def _page_numbering(text: str) -> tuple[int, int] | None:
    match = re.search(r"pag(?:ina)?\.?\s*(\d+)\s*(?:de|/)\s*(\d+)", normalize(text))
    if not match:
        return None
    current, total = int(match.group(1)), int(match.group(2))
    if 1 <= current <= total <= 200:
        return current, total
    return None


def _strong_new_title(page: PageInfo, classification: PageClassification) -> bool:
    if classification.confidence < 0.7:
        return False
    head = "\n".join(normalize(page.text).splitlines()[:15])
    if re.search(r"ordem de (?:compra|servico)\s+n?[º°]?\s*\d", head):
        return True
    titles = tuple(title for title in STRONG_TITLES if title not in ("ordem de compra", "ordem de servico"))
    return any(title in head for title in titles)


def _looks_like_continuation(page: PageInfo, classification: PageClassification, current_type: str) -> bool:
    if page.is_blank:
        return True
    if page.text_chars < 25:
        return True
    score = continuation_score(page.text, current_type)
    if score <= 0:
        return False
    if current_type in ("relatorio_medicao", "boletim_medicao"):
        # Measurement tables continue across pages, but a real purchase order
        # has its own title line and must start a new document.
        head = "\n".join(page.text.splitlines()[:12]).lower()
        if re.search(r"ordem de (?:compra|servico)\s+n?[º°]?\s*\d", head):
            return False
    return True


def segment_pages(pages: list[PageInfo], classifications: list[PageClassification]) -> list[DocumentProposal]:
    if len(pages) != len(classifications):
        raise ValueError("pages and classifications must have the same length")
    documents: list[DocumentProposal] = []
    current: DocumentProposal | None = None
    remaining_pages = 0

    def start(page: PageInfo, classification: PageClassification, numbering: tuple[int, int] | None) -> None:
        nonlocal current, remaining_pages
        current = DocumentProposal(
            type_id=classification.type_id if classification.type_id != "outro" else "outro",
            page_numbers=[page.number],
            confidence=classification.confidence,
        )
        documents.append(current)
        remaining_pages = numbering[1] - 1 if numbering and numbering[0] == 1 else 0

    for page, classification in zip(pages, classifications, strict=True):
        page_type = classification.type_id
        confidence = classification.confidence
        numbering = _page_numbering(page.text)

        if current is None:
            start(page, classification, numbering)
            continue

        if page.is_blank:
            current.page_numbers.append(page.number)
            continue

        if numbering and numbering[0] > 1:
            current.page_numbers.append(page.number)
            remaining_pages = max(0, numbering[1] - numbering[0])
            continue

        force_new = _strong_new_title(page, classification)
        if remaining_pages > 0:
            if numbering and numbering[0] > 1:
                current.page_numbers.append(page.number)
                remaining_pages = max(0, numbering[1] - numbering[0])
                continue
            if force_new:
                remaining_pages = 0
            else:
                current.page_numbers.append(page.number)
                remaining_pages -= 1
                if numbering and numbering[0] == numbering[1]:
                    remaining_pages = 0
                continue

        same_type = page_type == current.type_id
        current_has_title = _has_title(page.text, current.type_id)

        if not force_new and same_type:
            if current_has_title and confidence >= 0.9:
                start(page, classification, numbering)
            else:
                current.page_numbers.append(page.number)
                if numbering and numbering[0] == 1:
                    remaining_pages = numbering[1] - 1
            continue

        if not force_new and page_type == "fotos":
            if current.type_id == "fotos":
                current.page_numbers.append(page.number)
            else:
                start(page, classification, numbering)
            continue

        if not force_new and page_type == "outro" and _looks_like_continuation(page, classification, current.type_id):
            current.page_numbers.append(page.number)
            continue

        if (
            not force_new
            and current.type_id in CONTINUATION_FRIENDLY
            and _looks_like_continuation(page, classification, current.type_id)
        ):
            current.page_numbers.append(page.number)
            if numbering and numbering[0] == 1:
                remaining_pages = numbering[1] - 1
            continue

        start(page, classification, numbering)

    for document in documents:
        if len(document.page_numbers) > 1:
            confidences = [
                classification.confidence
                for classification in classifications
                if classification.page_number in document.page_numbers
            ]
            if confidences:
                document.confidence = min(0.99, sum(confidences) / len(confidences))
        document.status = "revisar" if document.confidence < 0.9 else "proposto"
    return documents
