"""Identifier normalization and deterministic document linking."""

from __future__ import annotations

import re
from decimal import Decimal, InvalidOperation

from agreemly.core.extract.common import identifier
from agreemly.core.models import DocumentProposal, ExtractedField, IdentifierValue, LinkProposal


def _field(proposal: DocumentProposal, name: str) -> ExtractedField | None:
    for field in proposal.fields:
        if field.name == name:
            return field
    return None


def _value(proposal: DocumentProposal, name: str) -> str | None:
    field = _field(proposal, name)
    if not field:
        return None
    return field.norm_value or field.raw_value


def _norm_key(value: str | None) -> str | None:
    if not value:
        return None
    return re.sub(r"[^0-9A-Za-z/.-]", "", value).upper()


def _norm_contract(value: str | None) -> str | None:
    if not value:
        return None
    cleaned = re.sub(r"[^0-9A-Za-z/]", "", value).upper()
    return cleaned or None


def _amount(proposal: DocumentProposal, name: str) -> Decimal | None:
    value = _value(proposal, name)
    if not value:
        return None
    try:
        return Decimal(value)
    except InvalidOperation:
        return None


def build_identifiers(proposal: DocumentProposal) -> list[IdentifierValue]:
    found: list[IdentifierValue] = []

    def add(scheme: str, raw: str | None, norm: str | None = None, confidence: float = 0.9) -> None:
        if not raw:
            return
        normalized = norm or _norm_key(raw)
        if not normalized:
            return
        if any(item.scheme == scheme and item.norm_value == normalized for item in found):
            return
        found.append(identifier(scheme, raw, normalized, confidence))

    type_id = proposal.type_id
    numero = _value(proposal, "numero")
    empenho = _value(proposal, "empenho")
    liquidacao = _value(proposal, "liquidacao")
    contrato = _value(proposal, "contrato")
    processo = _value(proposal, "processo") or _value(proposal, "processo_licitacao")
    fiscal = _value(proposal, "documento_fiscal_numero")
    cnpj = _value(proposal, "cnpj")

    if type_id == "nota_liquidacao":
        add("liquidacao", numero, _norm_key(numero))
        add("empenho", empenho, _norm_key(empenho))
        add("documento_fiscal", fiscal, _norm_key(fiscal))
    elif type_id == "nota_empenho":
        add("empenho", numero or empenho, _norm_key(numero or empenho))
    elif type_id == "nota_anulacao_empenho":
        add("anulacao", numero, _norm_key(numero))
        add("empenho", empenho, _norm_key(empenho))
    elif type_id == "nfe":
        add("nfe", _value(proposal, "chave_acesso"))
        add("documento_fiscal", numero, _norm_key(numero))
    elif type_id == "nfse":
        add("nfse", numero, _norm_key(numero))
        add("documento_fiscal", numero, _norm_key(numero))
    elif type_id == "nota_despesa_extra":
        add("nde", numero, _norm_key(numero))
        add("liquidacao", liquidacao, _norm_key(liquidacao))
        add("empenho", empenho, _norm_key(empenho))
        add("documento_fiscal", fiscal, _norm_key(fiscal))
    elif type_id == "ordem_compra_servico":
        add("ordem", numero, _norm_key(numero))
    elif type_id in ("relatorio_medicao", "boletim_medicao"):
        add("medicao", _value(proposal, "medicao"), _norm_key(_value(proposal, "medicao")))
    elif type_id == "contrato":
        add("contrato", numero, _norm_contract(numero))
    elif type_id in ("guia_iss", "guia_irrf", "guia_inss"):
        add("guia", _value(proposal, "codigo"), _norm_key(_value(proposal, "codigo")))

    add("contrato", contrato, _norm_contract(contrato))
    add("processo", processo, _norm_key(processo))
    add("cnpj", cnpj, re.sub(r"\D", "", cnpj) if cnpj else None)

    for field_name in (
        "cnpj_emitente",
        "cnpj_destinatario",
        "cnpj_prestador",
        "cnpj_tomador",
    ):
        value = _value(proposal, field_name)
        if value:
            add("cnpj", value, re.sub(r"\D", "", value))
    return found


def _ids(proposal: DocumentProposal, scheme: str) -> set[str]:
    return {item.norm_value for item in proposal.identifiers if item.scheme == scheme}


def _add(
    links: list[LinkProposal],
    seen: set[tuple[int, int, str]],
    source: int,
    target: int,
    relation: str,
    confidence: float,
    evidence: str,
) -> None:
    if source == target:
        return
    key = (source, target, relation)
    if key in seen:
        return
    seen.add(key)
    links.append(LinkProposal(source, target, relation, confidence, evidence))


def build_links(proposals: list[DocumentProposal]) -> list[LinkProposal]:
    links: list[LinkProposal] = []
    seen: set[tuple[int, int, str]] = set()
    for source_index, source in enumerate(proposals):
        source_ids = {
            scheme: _ids(source, scheme)
            for scheme in (
                "liquidacao",
                "empenho",
                "documento_fiscal",
                "nfe",
                "nfse",
                "nde",
                "ordem",
                "medicao",
                "contrato",
                "processo",
                "cnpj",
                "guia",
            )
        }
        for target_index, target in enumerate(proposals):
            if source_index == target_index:
                continue
            target_ids = {scheme: _ids(target, scheme) for scheme in source_ids}
            if source_ids["empenho"] & target_ids["empenho"] and target.type_id == "nota_empenho":
                _add(
                    links,
                    seen,
                    source_index,
                    target_index,
                    "refers_to_commitment",
                    0.98,
                    "shared commitment number",
                )
            if (
                source.type_id == "nota_liquidacao"
                and target.type_id in ("nfe", "nfse")
                and source_ids["documento_fiscal"] & target_ids["documento_fiscal"]
            ):
                _add(
                    links,
                    seen,
                    source_index,
                    target_index,
                    "refers_to_invoice",
                    0.96,
                    "invoice number in liquidation note",
                )
            if source.type_id == "nota_despesa_extra":
                if source_ids["liquidacao"] & target_ids["liquidacao"] and target.type_id == "nota_liquidacao":
                    _add(
                        links,
                        seen,
                        source_index,
                        target_index,
                        "refers_to_liquidation",
                        0.98,
                        "liquidation number in extra expense note",
                    )
                if source_ids["empenho"] & target_ids["empenho"] and target.type_id == "nota_empenho":
                    _add(
                        links,
                        seen,
                        source_index,
                        target_index,
                        "refers_to_commitment",
                        0.97,
                        "commitment number in extra expense note",
                    )
                if source_ids["documento_fiscal"] & target_ids["documento_fiscal"] and target.type_id in (
                    "nfe",
                    "nfse",
                ):
                    _add(
                        links,
                        seen,
                        source_index,
                        target_index,
                        "refers_to_invoice",
                        0.95,
                        "invoice number in extra expense note",
                    )
            if (
                source.type_id in ("ordem_compra_servico", "relatorio_medicao", "boletim_medicao", "nota_liquidacao")
                and source_ids["contrato"] & target_ids["contrato"]
                and target.type_id in ("contrato", "aditivo")
            ):
                _add(
                    links,
                    seen,
                    source_index,
                    target_index,
                    "refers_to_contract",
                    0.93,
                    "shared contract number",
                )
            if (
                source.type_id == "nota_anulacao_empenho"
                and target.type_id == "nota_empenho"
                and source_ids["empenho"] & target_ids["empenho"]
            ):
                _add(
                    links,
                    seen,
                    source_index,
                    target_index,
                    "refers_to_commitment",
                    0.98,
                    "commitment number in cancellation note",
                )
            if (
                source.type_id == "nota_liquidacao"
                and target.type_id == "nota_empenho"
                and source_ids["empenho"] & target_ids["empenho"]
            ):
                _add(
                    links,
                    seen,
                    source_index,
                    target_index,
                    "refers_to_commitment",
                    0.98,
                    "commitment number in liquidation note",
                )
            if source.type_id in ("comprovante_pagamento", "guia_iss", "guia_irrf", "guia_inss") and target.type_id in (
                "nota_liquidacao",
                "nota_despesa_extra",
                "nfe",
                "nfse",
                "guia_iss",
                "guia_irrf",
                "guia_inss",
            ):
                source_amount = (
                    _amount(source, "valor") or _amount(source, "valor_liquido") or _amount(source, "valor_total")
                )
                target_amount = (
                    _amount(target, "valor")
                    or _amount(target, "valor_liquido")
                    or _amount(target, "valor_total")
                    or _amount(target, "valor_retido")
                )
                if (
                    source_amount is not None
                    and target_amount is not None
                    and abs(source_amount - target_amount) <= Decimal("0.02")
                ):
                    relation = "pays" if source.type_id == "comprovante_pagamento" else "refers_to_charge"
                    _add(
                        links,
                        seen,
                        source_index,
                        target_index,
                        relation,
                        0.82,
                        "same amount within the block",
                    )
    return links
