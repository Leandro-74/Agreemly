from __future__ import annotations

from agreemly.core.catalog import classify_page, classify_text, folder_for, get_type
from tests.helpers import synthetic_pages


def test_classifies_synthetic_documents() -> None:
    pages = synthetic_pages()
    expected = [
        "nota_liquidacao",
        "nota_empenho",
        "nfse",
        "nota_despesa_extra",
        "comprovante_pagamento",
        "nfe",
    ]
    for lines, expected_type in zip(pages, expected, strict=True):
        classification = classify_text("\n".join(lines))
        assert classification.type_id == expected_type, (expected_type, classification)
        assert classification.confidence >= 0.7


def test_image_only_page_is_photo() -> None:
    classification = classify_page("", page_number=1, text_chars=0, image_count=1)
    assert classification.type_id == "fotos"


def test_blank_page_is_other() -> None:
    classification = classify_page("", page_number=1, text_chars=0, image_count=0, is_blank=True)
    assert classification.type_id == "outro"
    assert classification.confidence < 0.5


def test_folder_and_beta_flags() -> None:
    assert folder_for("nota_liquidacao") == "nota-de-liquidacao"
    assert folder_for("cartao_cnpj") == "cartao-cnpj"
    assert get_type("aditivo").beta is True
    assert get_type("nota_liquidacao").beta is False
