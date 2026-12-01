from __future__ import annotations

import re

from agreemly.core.extract import extract_document
from agreemly.core.extract.common import (
    parse_brl,
    validate_cnpj,
    validate_nfe_key,
)
from agreemly.core.link import build_identifiers, build_links
from agreemly.core.models import DocumentProposal, PageInfo
from agreemly.core.validate import has_errors, validate_document
from tests.helpers import cnpj_from_base, nfe_key, synthetic_pages


def _pages() -> list[PageInfo]:
    return [
        PageInfo(
            number=index + 1,
            width_pt=595,
            height_pt=842,
            text="\n".join(lines),
            text_chars=len(re.sub(r"\s+", "", "\n".join(lines))),
        )
        for index, lines in enumerate(synthetic_pages())
    ]


def test_liquidation_extraction_and_validation() -> None:
    pages = _pages()
    fields, _ = extract_document("nota_liquidacao", [pages[0]])
    values = {field.name: field.norm_value or field.raw_value for field in fields}
    assert values["numero"] == "1234/2026"
    assert values["data"] == "2026-01-10"
    assert values["data_vencimento"] == "2026-01-20"
    assert values["empenho"] == "100-1/2026"
    assert values["valor_liquido"] == "990.00"
    assert values["valor_retido"] == "10.00"
    assert values["documento_fiscal_numero"] == "55"
    assert values["documento_fiscal_tipo"] == "NFSe"
    assert not has_errors(validate_document("nota_liquidacao", fields))


def test_empenho_nfse_nde_and_receipt() -> None:
    pages = _pages()
    for type_id, index in (
        ("nota_empenho", 1),
        ("nfse", 2),
        ("nota_despesa_extra", 3),
        ("comprovante_pagamento", 4),
        ("nfe", 5),
    ):
        fields, _ = extract_document(type_id, [pages[index]])
        results = validate_document(type_id, fields)
        assert not has_errors(results), (type_id, [(f.name, f.norm_value) for f in fields], results)


def test_nfe_key_and_cnpj_validators() -> None:
    cnpj = cnpj_from_base("112223330001")
    assert validate_cnpj(cnpj)
    key = nfe_key(cnpj.replace(".", "").replace("/", "").replace("-", ""))
    assert validate_nfe_key(key)
    assert not validate_nfe_key("0" * 44)
    assert parse_brl("R$ 1.234,56") is not None


def test_links_between_synthetic_documents() -> None:
    pages = _pages()
    proposals: list[DocumentProposal] = []
    for type_id, page in zip(
        ("nota_liquidacao", "nota_empenho", "nfse", "nota_despesa_extra", "comprovante_pagamento", "nfe"),
        pages,
        strict=True,
    ):
        fields, _ = extract_document(type_id, [page])
        proposal = DocumentProposal(type_id=type_id, page_numbers=[page.number], confidence=0.97)
        proposal.fields = fields
        proposal.identifiers = build_identifiers(proposal)
        proposals.append(proposal)
    links = build_links(proposals)
    relations = {
        (proposals[link.source_index].type_id, proposals[link.target_index].type_id, link.relation) for link in links
    }
    assert ("nota_liquidacao", "nota_empenho", "refers_to_commitment") in relations
    assert ("nota_liquidacao", "nfse", "refers_to_invoice") in relations
    assert ("nota_despesa_extra", "nota_liquidacao", "refers_to_liquidation") in relations
    assert ("comprovante_pagamento", "nota_liquidacao", "pays") in relations
