from __future__ import annotations

from agreemly.core.models import PageClassification, PageInfo
from agreemly.core.segment import segment_pages


def _page(number: int, text: str) -> PageInfo:
    return PageInfo(number=number, width_pt=595, height_pt=842, text=text, text_chars=len(text))


def _classification(number: int, type_id: str, confidence: float = 0.97) -> PageClassification:
    return PageClassification(page_number=number, type_id=type_id, confidence=confidence)


def test_page_numbering_groups_continuation_pages() -> None:
    pages = [
        _page(1, "RELATORIO MEDICAO 1 Pagina 1 de 3"),
        _page(2, "Pagina 2 de 3"),
        _page(3, "Pagina 3 de 3"),
    ]
    classes = [
        _classification(1, "relatorio_medicao"),
        _classification(2, "outro", 0.2),
        _classification(3, "outro", 0.2),
    ]
    documents = segment_pages(pages, classes)
    assert len(documents) == 1
    assert documents[0].page_numbers == [1, 2, 3]


def test_measurement_table_continuation_attaches() -> None:
    pages = [
        _page(1, "BOLETIM DE MEDICAO CONTRATO N 02/2026 CONTRATADA LTDA"),
        _page(2, "CONTRATADA LTDA CONTRATO N 02/2026 QUANT PRECO UNIT"),
    ]
    classes = [
        _classification(1, "boletim_medicao"),
        _classification(2, "contrato", 0.72),
    ]
    documents = segment_pages(pages, classes)
    assert len(documents) == 1
    assert documents[0].type_id == "boletim_medicao"
    assert documents[0].page_numbers == [1, 2]


def test_real_order_title_starts_new_document() -> None:
    pages = [
        _page(1, "BOLETIM DE MEDICAO CONTRATO N 02/2026 CONTRATADA LTDA"),
        _page(2, "ORDEM DE COMPRA 869 / 2026 CONTRATO CT02/2026"),
    ]
    classes = [
        _classification(1, "boletim_medicao"),
        _classification(2, "ordem_compra_servico"),
    ]
    documents = segment_pages(pages, classes)
    assert [document.type_id for document in documents] == ["boletim_medicao", "ordem_compra_servico"]
