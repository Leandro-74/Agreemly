"""Field and identifier extraction for each document type."""

from __future__ import annotations

import re

from agreemly.core.extract.common import (
    CURRENCY_RE,
    DATE_RE,
    currency_field,
    date_field,
    extract_cnpjs,
    find_labeled,
    identifier,
    nfe_key_digits,
    nfe_key_parts,
    parse_brl,
    parse_date_from_text,
    text_field,
    value_of,
)
from agreemly.core.models import ExtractedField, IdentifierValue, PageInfo


def _pages_text(pages: list[PageInfo]) -> str:
    return "\n\n".join(page.text for page in pages)


def _first_currency(
    pages: list[PageInfo], name: str, patterns: tuple[str, ...], extractor: str
) -> ExtractedField | None:
    for page in pages:
        for pattern in patterns:
            match = re.search(pattern, page.text, re.IGNORECASE | re.DOTALL)
            if match:
                raw = match.group(1) if match.groups() else match.group(0)
                field = currency_field(name, raw, page.number, extractor)
                if field:
                    return field
    return None


def _first_date(pages: list[PageInfo], name: str, patterns: tuple[str, ...], extractor: str) -> ExtractedField | None:
    for page in pages:
        for pattern in patterns:
            match = re.search(pattern, page.text, re.IGNORECASE | re.DOTALL)
            if match:
                raw = match.group(1) if match.groups() else match.group(0)
                field = date_field(name, raw, page.number, extractor)
                if field:
                    return field
    return None


def _first_text(pages: list[PageInfo], name: str, patterns: tuple[str, ...], extractor: str) -> ExtractedField | None:
    for page in pages:
        for pattern in patterns:
            match = re.search(pattern, page.text, re.IGNORECASE | re.DOTALL)
            if match:
                raw = match.group(1) if match.groups() else match.group(0)
                field = text_field(name, raw, page.number, extractor)
                if field:
                    return field
    return None


def _first_labeled(
    pages: list[PageInfo],
    name: str,
    labels: tuple[str, ...],
    value_pattern: str,
    extractor: str,
    *,
    as_currency: bool = False,
    as_date: bool = False,
) -> ExtractedField | None:
    for page in pages:
        found = find_labeled(page.text, labels, value_pattern)
        if not found:
            continue
        raw = _clean(found[0])
        if not raw:
            continue
        if as_currency:
            field = currency_field(name, raw, page.number, extractor)
        elif as_date:
            field = date_field(name, raw, page.number, extractor)
        else:
            field = text_field(name, raw, page.number, extractor)
        if field:
            return field
    return None


def _append(fields: list[ExtractedField], field: ExtractedField | None) -> None:
    if field and not any(existing.name == field.name for existing in fields):
        fields.append(field)


def _clean(value: str | None) -> str | None:
    if not value:
        return None
    cleaned = re.sub(r"^[\s:;.\-]+", "", value).strip()
    return cleaned or None


def _title_window(pages: list[PageInfo], title_pattern: str, max_lines: int = 40) -> tuple[PageInfo, str] | None:
    for page in pages:
        match = re.search(title_pattern, page.text, re.IGNORECASE)
        if match:
            window = "\n".join(page.text[match.end() :].splitlines()[:max_lines])
            return page, window
    return None


def _window_value(
    pages: list[PageInfo],
    title_pattern: str,
    name: str,
    value_patterns: tuple[str, ...],
    extractor: str,
    *,
    max_lines: int = 40,
    as_currency: bool = False,
    as_date: bool = False,
) -> ExtractedField | None:
    found = _title_window(pages, title_pattern, max_lines)
    if not found:
        return None
    page, window = found
    for pattern in value_patterns:
        match = re.search(pattern, window, re.IGNORECASE | re.DOTALL)
        if not match:
            continue
        raw = match.group(1) if match.groups() else match.group(0)
        if as_currency:
            return currency_field(name, raw, page.number, extractor)
        if as_date:
            return date_field(name, raw, page.number, extractor)
        return text_field(name, raw, page.number, extractor)
    return None


def _labeled_value(
    pages: list[PageInfo],
    name: str,
    labels: tuple[str, ...],
    value_pattern: str,
    extractor: str,
    *,
    lookahead: int = 8,
    as_currency: bool = False,
    as_date: bool = False,
) -> ExtractedField | None:
    for page in pages:
        found = find_labeled(page.text, labels, value_pattern, lookahead=lookahead)
        if not found:
            continue
        raw = _clean(found[0])
        if not raw:
            continue
        if as_currency:
            return currency_field(name, raw, page.number, extractor)
        if as_date:
            return date_field(name, raw, page.number, extractor)
        return text_field(name, raw, page.number, extractor)
    return None


def _regex_group(pages: list[PageInfo], name: str, pattern: str, extractor: str) -> ExtractedField | None:
    for page in pages:
        match = re.search(pattern, page.text, re.IGNORECASE | re.DOTALL)
        if match:
            raw = match.group(1) if match.groups() else match.group(0)
            return text_field(name, _clean(raw), page.number, extractor)
    return None


def _earliest_date(pages: list[PageInfo], name: str, extractor: str) -> ExtractedField | None:
    for page in pages:
        parsed = [parse_date_from_text(value) for value in re.findall(DATE_RE, page.text)]
        dates = [value for value in parsed if value is not None]
        if dates:
            return date_field(name, min(dates).strftime("%d/%m/%Y"), page.number, extractor, 0.85)
    return None


def _labeled_last_currency(
    pages: list[PageInfo],
    name: str,
    labels: tuple[str, ...],
    extractor: str,
    *,
    lookahead: int = 14,
) -> ExtractedField | None:
    normalized_labels = tuple(label.lower() for label in labels)
    for page in pages:
        lines = page.text.splitlines()
        normalized_lines = [line.lower() for line in lines]
        for index, line in enumerate(normalized_lines):
            if not any(label in line for label in normalized_labels):
                continue
            window = "\n".join(lines[index : index + lookahead + 1])
            amounts = [parse_brl(match) for match in re.findall(CURRENCY_RE, window)]
            positive = [amount for amount in amounts if amount is not None and amount > 0]
            if positive:
                amount = positive[-1]
                return currency_field(name, f"{amount:.2f}", page.number, extractor, 0.9)
    return None


def _last_cnpj(pages: list[PageInfo]) -> str | None:
    for page in reversed(pages):
        found = extract_cnpjs(page.text)
        if found:
            return found[-1]
    return None


def _all_cnpjs(pages: list[PageInfo]) -> list[str]:
    seen: list[str] = []
    for page in pages:
        for cnpj in extract_cnpjs(page.text):
            if cnpj not in seen:
                seen.append(cnpj)
    return seen


def _page_for_text(pages: list[PageInfo], needle: str) -> int | None:
    for page in pages:
        if needle.lower() in page.text.lower():
            return page.number
    return None


def extract_nota_liquidacao(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    found = _title_window(pages, r"Nota de Liquida[cç][aã]o", 40)
    if found:
        page, window = found
        numbers = re.findall(r"\d{1,6}/\d{4}", window)
        if numbers:
            _append(fields, text_field("numero", numbers[0], page.number, "nota_liquidacao", 0.95))
        dates = re.findall(DATE_RE, window)
        if dates:
            _append(fields, date_field("data", dates[0], page.number, "nota_liquidacao", 0.95))
        if len(dates) > 1:
            _append(fields, date_field("data_vencimento", dates[1], page.number, "nota_liquidacao", 0.95))
        empenhos = re.findall(r"\d{1,6}\s*-\s*\d?\s*/\s*\d{4}", window)
        if empenhos:
            _append(fields, text_field("empenho", empenhos[0], page.number, "nota_liquidacao", 0.95))
    _append(
        fields,
        _labeled_value(pages, "numero", ("numero", "nº"), r"\d{1,6}/\d{4}", "nota_liquidacao", lookahead=6),
    )
    for page in pages:
        match = re.search(
            r"V[ií]nculo:\s*(.*?)(?:\n\s*Conta Obriga|\n\s*Credor|\Z)", page.text, re.IGNORECASE | re.DOTALL
        )
        if match:
            raw = _clean(re.sub(r"\s+", " ", match.group(1)))
            if raw:
                _append(fields, text_field("vinculo", raw, page.number, "nota_liquidacao", 0.9))
                break
    _append(
        fields,
        _labeled_value(pages, "credor", ("credor",), r"[^\n]{2,150}", "nota_liquidacao", lookahead=2),
    )
    _append(
        fields,
        _labeled_value(pages, "processo", ("numero do processo",), r"[0-9./-]{1,30}", "nota_liquidacao", lookahead=3),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "processo_licitacao",
            ("processo licitacao",),
            r"[0-9./-]{1,30}",
            "nota_liquidacao",
            lookahead=3,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "contrato",
            ("numero do contrato",),
            r"[A-Z]{0,4}\s*\d{1,8}\s*/\s*\d{4}",
            "nota_liquidacao",
            lookahead=3,
        ),
    )
    _append(
        fields,
        _first_currency(pages, "valor_liquidado", (r"VALOR LIQUIDADO:\s*(" + CURRENCY_RE + ")",), "nota_liquidacao"),
    )
    _append(
        fields,
        _first_currency(pages, "valor_retido", (r"VALOR RETIDO:\s*(" + CURRENCY_RE + ")",), "nota_liquidacao"),
    )
    _append(
        fields,
        _first_currency(pages, "valor_liquido", (r"VALOR L[IÍ]QUIDO:\s*(" + CURRENCY_RE + ")",), "nota_liquidacao"),
    )
    _append(
        fields,
        _first_currency(pages, "valor_empenho", (r"Valor do Empenho:\s*(" + CURRENCY_RE + ")",), "nota_liquidacao"),
    )
    for retention, label in (
        ("retencao_inss", "INSS"),
        ("retencao_irrf", "IRRF"),
        ("retencao_iss", "ISS"),
    ):
        _append(
            fields,
            _first_currency(pages, retention, (rf"{label}[^\n]{{0,120}}?(" + CURRENCY_RE + ")",), "nota_liquidacao"),
        )
    fiscal_type = _first_text(
        pages,
        "documento_fiscal_tipo",
        (r"Nota Fiscal de Presta[cç][aã]o de Servi[cç]o[^\n]*", r"Nota Fiscal Eletr[oô]nica[^\n]*"),
        "nota_liquidacao",
    )
    if fiscal_type:
        value = fiscal_type.raw_value.lower()
        fiscal_type.raw_value = "NFSe" if "servico" in value or "serviço" in value else "NFe"
        fiscal_type.norm_value = fiscal_type.raw_value
        _append(fields, fiscal_type)
    for page in pages:
        block = re.search(r"DOCUMENTOS FISCAIS(.*?)(?:RETEN|$)", page.text, re.IGNORECASE | re.DOTALL)
        if not block:
            continue
        lines = [line.strip() for line in block.group(1).splitlines() if line.strip()]
        for index, line in enumerate(lines):
            if re.fullmatch(r"\d{1,9}", line) and index + 1 < len(lines) and re.search(DATE_RE, lines[index + 1]):
                _append(
                    fields,
                    text_field("documento_fiscal_numero", line, page.number, "nota_liquidacao", 0.95),
                )
                break
    _append(
        fields,
        _first_text(
            pages,
            "historico",
            (r"Hist[oó]rico\s*(.{20,600}?)(?:VALOR LIQUIDADO|VALOR RETIDO|VALOR L[IÍ]QUIDO|Dados do empenho)",),
            "nota_liquidacao",
        ),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "nota_liquidacao"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_nota_empenho(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _regex_group(
            pages,
            "numero",
            r"(?<![\d./])\d{1,6}(?:\s*-\s*\d)?\s*/\s*\d{4}(?![\d./-])",
            "nota_empenho",
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "data",
            ("data de emissao",),
            DATE_RE,
            "nota_empenho",
            lookahead=4,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "data_vencimento",
            ("data vencimento",),
            DATE_RE,
            "nota_empenho",
            lookahead=4,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "valor",
            ("valor deste subempenho", "valor deste empenho", "valor do empenho"),
            CURRENCY_RE,
            "nota_empenho",
            lookahead=4,
            as_currency=True,
        ),
    )
    for page in pages:
        match = re.search(
            r"(?:C[OÓ]DIGO\s+)?V[IÍ]NCULO:\s*(.*?)(?:\n\s*UNIDADE|\n\s*CREDOR|\Z)",
            page.text,
            re.IGNORECASE | re.DOTALL,
        )
        if match:
            raw = _clean(re.sub(r"\s+", " ", match.group(1)))
            if raw:
                _append(fields, text_field("vinculo", raw, page.number, "nota_empenho", 0.9))
                break
    _append(
        fields,
        _labeled_value(pages, "credor", ("credor",), r"[^\n]{2,150}", "nota_empenho", lookahead=3),
    )
    _append(
        fields,
        _labeled_value(pages, "processo", ("processo",), r"[0-9./-]{1,30}", "nota_empenho", lookahead=5),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "nota_empenho"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_nota_anulacao(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _labeled_value(
            pages,
            "numero",
            ("numero",),
            r"\d{1,6}/\d{4}",
            "nota_anulacao_empenho",
            lookahead=4,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "data",
            ("data estorno", "data do empenho"),
            DATE_RE,
            "nota_anulacao_empenho",
            lookahead=4,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "empenho",
            ("numero do empenho",),
            r"(?<![\d./])\d{1,6}(?:\s*-\s*\d)?\s*/\s*\d{4}(?![\d./-])",
            "nota_anulacao_empenho",
            lookahead=3,
        ),
    )
    _append(
        fields,
        _first_currency(pages, "valor", (CURRENCY_RE,), "nota_anulacao_empenho"),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "nota_anulacao_empenho"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_nfe(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    text = _pages_text(pages)
    key = nfe_key_digits(text)
    if key:
        parts = nfe_key_parts(key)
        _append(fields, text_field("chave_acesso", key, pages[0].number, "nfe", 0.99))
        _append(fields, text_field("numero", parts.get("numero", ""), pages[0].number, "nfe", 0.99))
        _append(fields, text_field("serie", parts.get("serie", ""), pages[0].number, "nfe", 0.99))
        if parts.get("aamm"):
            year = 2000 + int(parts["aamm"][:2])
            month = int(parts["aamm"][2:])
            _append(
                fields,
                text_field("periodo", f"{year:04d}-{month:02d}", pages[0].number, "nfe", 0.9),
            )
    _append(fields, _first_labeled(pages, "numero", ("numero nf-e", "numero"), r"\d{3,9}", "nfe"))
    _append(
        fields,
        _labeled_value(
            pages,
            "data_emissao",
            ("data de emissao", "data da emissao"),
            DATE_RE,
            "nfe",
            lookahead=4,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "valor_total",
            ("valor total da nota fiscal",),
            CURRENCY_RE,
            "nfe",
            lookahead=6,
            as_currency=True,
        ),
    )
    _append(
        fields,
        _labeled_last_currency(
            pages,
            "valor_total",
            ("valor total da nota",),
            "nfe",
            lookahead=14,
        ),
    )
    cnpjs = _all_cnpjs(pages)
    if cnpjs:
        _append(fields, text_field("cnpj_emitente", cnpjs[0], pages[0].number, "nfe", 0.95))
    if len(cnpjs) > 1:
        _append(fields, text_field("cnpj_destinatario", cnpjs[1], pages[0].number, "nfe", 0.95))
    identifiers = _identifiers_from_fields(fields)
    if key:
        identifiers.append(identifier("nfe", key, key, 0.99))
    return fields, identifiers


def extract_nfse(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _labeled_value(
            pages,
            "numero",
            ("numero da nfs-e", "numero da nfse"),
            r"\d{1,9}",
            "nfse",
            lookahead=8,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "data_emissao",
            ("data e hora da emissao da nfs-e", "data e hora da emissao da nfse"),
            DATE_RE,
            "nfse",
            lookahead=6,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "valor_total",
            ("valor total da nfs-e", "valor total da nfse"),
            CURRENCY_RE,
            "nfse",
            lookahead=10,
            as_currency=True,
        ),
    )
    _append(
        fields,
        _regex_group(
            pages,
            "descricao_servico",
            r"Descri[cç][aã]o do Servi[cç]o\s*(.{10,600}?)(?:TRIBUTA|VALOR TOTAL|$)",
            "nfse",
        ),
    )
    cnpjs = _all_cnpjs(pages)
    if cnpjs:
        _append(fields, text_field("cnpj_prestador", cnpjs[0], pages[0].number, "nfse", 0.95))
    if len(cnpjs) > 1:
        _append(fields, text_field("cnpj_tomador", cnpjs[1], pages[0].number, "nfse", 0.95))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_cartao_cnpj(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    cnpjs = _all_cnpjs(pages)
    if cnpjs:
        _append(fields, text_field("cnpj", cnpjs[0], pages[0].number, "cartao_cnpj", 0.95))
    _append(
        fields,
        _labeled_value(
            pages,
            "razao_social",
            ("nome empresarial",),
            r"[^\n]{2,150}",
            "cartao_cnpj",
            lookahead=3,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "data_abertura",
            ("data de abertura",),
            DATE_RE,
            "cartao_cnpj",
            lookahead=5,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "situacao_cadastral",
            ("situacao cadastral",),
            r"[^\n]{2,40}",
            "cartao_cnpj",
            lookahead=3,
        ),
    )
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_nde(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _first_labeled(
            pages,
            "numero",
            ("nº. / ano", "n°. / ano", "n. / ano", "numero"),
            r"\d{1,6}/\d{4}",
            "nota_despesa_extra",
        ),
    )
    _append(
        fields,
        _first_date(pages, "data", (r"Data Emiss[aã]o:\s*(\d{2}/\d{2}/\d{4})",), "nota_despesa_extra"),
    )
    _append(
        fields,
        _first_date(pages, "data_vencimento", (r"Data Vencto:\s*(\d{2}/\d{2}/\d{4})",), "nota_despesa_extra"),
    )
    _append(
        fields,
        _first_currency(
            pages,
            "valor",
            (
                r"Valor Nota:\s*(?:\n[^\n]*){0,3}?(" + CURRENCY_RE + ")",
                r"Total L[IÍ]quido:\s*(?:\n[^\n]*){0,3}?(" + CURRENCY_RE + ")",
            ),
            "nota_despesa_extra",
        ),
    )
    _append(
        fields,
        _first_labeled(
            pages,
            "empenho",
            ("empenho",),
            r"\d{1,6}\s*[-–]\s*\d?\s*/\s*\d{4}",
            "nota_despesa_extra",
        ),
    )
    _append(
        fields,
        _first_labeled(
            pages,
            "liquidacao",
            ("liquidação", "liquidacao"),
            r"\d{1,6}/\d{4}",
            "nota_despesa_extra",
        ),
    )
    _append(
        fields,
        _first_text(
            pages,
            "documento_fiscal_numero",
            (r"Nota Fiscal[^\n]{0,120}?n[º°]?\s*(\d{1,9})",),
            "nota_despesa_extra",
        ),
    )
    _append(fields, _first_labeled(pages, "conta", ("conta",), r"\d{5,25}", "nota_despesa_extra"))
    _append(
        fields,
        _first_text(pages, "destinacao", (r"Destin\. Recursos:\s*([^\n]+)",), "nota_despesa_extra"),
    )
    _append(fields, _first_labeled(pages, "credor", ("credor",), r"[^\n]{2,150}", "nota_despesa_extra"))
    text = _pages_text(pages).lower()
    if "irrf" in text:
        _append(fields, text_field("retencao", "IRRF", pages[0].number, "nota_despesa_extra"))
    elif "inss" in text:
        _append(fields, text_field("retencao", "INSS", pages[0].number, "nota_despesa_extra"))
    elif "iss" in text:
        _append(fields, text_field("retencao", "ISS", pages[0].number, "nota_despesa_extra"))
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "nota_despesa_extra"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_ordem(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _regex_group(
            pages,
            "numero",
            r"ORDEM DE (?:COMPRA|SERVICO)\s*(\d+\s*/\s*\d{4})",
            "ordem_compra_servico",
        ),
    )
    _append(
        fields,
        _labeled_value(pages, "data", ("data",), DATE_RE, "ordem_compra_servico", lookahead=2, as_date=True),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "data_vencimento",
            ("data de vencimento",),
            DATE_RE,
            "ordem_compra_servico",
            lookahead=2,
            as_date=True,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "contrato",
            ("contrato",),
            r"[A-Z]{0,4}\s*\d{1,8}\s*/\s*\d{4}",
            "ordem_compra_servico",
            lookahead=3,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "processo_licitacao",
            ("licitacao numero/ano", "licitacao"),
            r"[0-9./-]{1,30}",
            "ordem_compra_servico",
            lookahead=3,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "fornecedor",
            ("razao social",),
            r"[^\n]{2,150}",
            "ordem_compra_servico",
            lookahead=2,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "valor",
            ("total geral",),
            CURRENCY_RE,
            "ordem_compra_servico",
            lookahead=4,
            as_currency=True,
        ),
    )
    _append(
        fields,
        _first_text(
            pages,
            "finalidade",
            (r"Finalidade\s*(.{10,500}?)(?:Hist[oó]rico|Item|$)",),
            "ordem_compra_servico",
        ),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "ordem_compra_servico"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_medicao(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _labeled_value(
            pages,
            "contrato",
            ("contrato n", "contrato n°", "contrato"),
            r"\d{1,6}\s*/\s*\d{4}",
            "boletim_medicao",
            lookahead=8,
        ),
    )
    _append(
        fields,
        _window_value(
            pages,
            r"Boletim de Medi[cç][aã]o",
            "medicao",
            (r"(\d{1,6}\s*/\s*\d{4})",),
            "boletim_medicao",
            max_lines=10,
        ),
    )
    _append(
        fields,
        _regex_group(
            pages,
            "periodo",
            r"PER[IÍ]ODO DA MEDI[CÇ][AÃ]O\s*(?:\n[^\n]*){0,4}?(\d{2}/\d{2}/\d{4}\s*a\s*\d{2}/\d{2}/\d{4})",
            "boletim_medicao",
        ),
    )
    _append(
        fields,
        _regex_group(
            pages,
            "data",
            r"N[°º]\s*da\s*(?:\n[^\n]*){0,5}?(\d{2}/\d{2}/\d{4})",
            "boletim_medicao",
        ),
    )
    _append(
        fields,
        _first_currency(
            pages,
            "valor",
            (r"MEDI[CÇ][AÃ]O ATUAL:\s*(?:\n[^\n]*){0,6}?(" + CURRENCY_RE + ")",),
            "boletim_medicao",
        ),
    )
    _append(
        fields,
        _first_currency(
            pages,
            "saldo",
            (r"SALDO:\s*(?:\n[^\n]*){0,4}?(" + CURRENCY_RE + ")",),
            "boletim_medicao",
        ),
    )
    _append(
        fields,
        _labeled_value(pages, "obra", ("obra",), r"[^\n]{5,150}", "boletim_medicao", lookahead=3),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "contratada",
            ("contratada",),
            r"[^\n]*(?:LTDA|CNPJ|S\.A\.)[^\n]*",
            "boletim_medicao",
            lookahead=8,
        ),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "boletim_medicao"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_relatorio_medicao(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _regex_group(
            pages,
            "contrato",
            r"CONTRATO ADMINISTRATIVO\s*(\d+\s*/\s*\d{4})",
            "relatorio_medicao",
        ),
    )
    _append(
        fields,
        _regex_group(
            pages,
            "medicao",
            r"RELAT[OÓ]RIO MEDI[CÇ][AÃ]O\s*(\d+)",
            "relatorio_medicao",
        ),
    )
    _append(
        fields,
        _regex_group(
            pages,
            "periodo",
            r"(de\s*\d{2}/\d{2}/\d{4}\s*a\s*\d{2}/\d{2}/\d{4})",
            "relatorio_medicao",
        ),
    )
    _append(
        fields,
        _regex_group(
            pages,
            "data",
            r"de\s*\d{2}/\d{2}/\d{4}\s*a\s*(\d{2}/\d{2}/\d{4})",
            "relatorio_medicao",
        ),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "relatorio_medicao"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_contrato(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _first_text(
            pages,
            "numero",
            (
                r"CONTRATO ADMINISTRATIVO\s*(\d+\s*/\s*\d{4})",
                r"CONTRATO N[º°]?[:\s]*(\d+\s*/\s*\d{4})",
            ),
            "contrato",
        ),
    )
    _append(fields, _first_date(pages, "data", (r"(\d{2}/\d{2}/\d{4})",), "contrato"))
    _append(
        fields,
        _first_currency(
            pages,
            "valor",
            (r"valor total[^\n]*(" + CURRENCY_RE + ")", r"R\$\s*(" + CURRENCY_RE + ")"),
            "contrato",
        ),
    )
    _append(fields, _first_text(pages, "contratante", (r"CONTRATANTE[:\s]*([^\n]+)",), "contrato"))
    _append(fields, _first_text(pages, "contratada", (r"CONTRATADA[:\s]*([^\n]+)",), "contrato"))
    _append(
        fields,
        _first_text(pages, "objeto", (r"OBJETO[:\s]*(.{10,500}?)(?:CL[AÁ]USULA|VALOR|$)",), "contrato"),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "contrato"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_comprovante(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _labeled_value(
            pages,
            "data",
            ("data do pagamento", "debito em", "data do processamento", "data do documento"),
            DATE_RE,
            "comprovante",
            lookahead=4,
            as_date=True,
        ),
    )
    _append(fields, _earliest_date(pages, "data", "comprovante"))
    _append(
        fields,
        _first_currency(
            pages,
            "valor",
            (
                r"VALOR:\s*R?\$?\s*(?:\n[^\n]*){0,40}?(" + CURRENCY_RE + ")",
                r"VALOR TOTAL\s*(?:\n[^\n]*){0,30}?(" + CURRENCY_RE + ")",
                r"VALOR DO DOCUMENTO\s*(?:\n[^\n]*){0,5}?(" + CURRENCY_RE + ")",
                r"\(=\)\s*Valor do Documento\s*(?:\n[^\n]*){0,5}?(" + CURRENCY_RE + ")",
                r"Total\s*(?:\n[^\n]*){0,5}?(" + CURRENCY_RE + ")",
            ),
            "comprovante",
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "beneficiario",
            ("beneficiario",),
            r"[^\n]*(?:MUNICIPIO|PM |LTDA|CNPJ|S\.A\.)[^\n]*",
            "comprovante",
            lookahead=8,
        ),
    )
    _append(
        fields,
        _labeled_value(
            pages,
            "pagador",
            ("pagador:", "pagador"),
            r"[^\n]*(?:MUNICIPIO|PM |LTDA|CNPJ|S\.A\.)[^\n]*",
            "comprovante",
            lookahead=4,
        ),
    )
    _append(
        fields,
        _first_text(
            pages,
            "banco",
            (r"(Banco do Brasil|CAIXA|Bradesco|Ita[uú]|Santander|Sicredi|Sicoob)",),
            "comprovante",
        ),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "comprovante"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_guia(pages: list[PageInfo], kind: str) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(fields, text_field("tipo", kind, pages[0].number, "guia"))
    _append(
        fields,
        _first_currency(
            pages,
            "valor",
            (r"Valor[^\n]*(" + CURRENCY_RE + ")", r"R\$\s*(" + CURRENCY_RE + ")"),
            "guia",
        ),
    )
    _append(fields, _first_text(pages, "competencia", (r"Compet[eê]ncia[:\s]*(\d{2}/\d{4})",), "guia"))
    _append(fields, _first_text(pages, "codigo", (r"C[oó]digo[:\s]*([0-9.-]{3,30})",), "guia"))
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "guia"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_solicitacao(
    pages: list[PageInfo],
) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(
        fields,
        _first_text(
            pages,
            "numero",
            (r"SOLICITA[CÇ][AÃ]O DE FORNECIMENTO N[º°]?\s*(\d+\s*/\s*\d{4})",),
            "solicitacao",
        ),
    )
    _append(fields, _first_date(pages, "data", (r"(\d{2}/\d{2}/\d{4})",), "solicitacao"))
    _append(
        fields,
        _first_labeled(pages, "fornecedor", ("fornecedor", "nome"), r"[^\n]{2,150}", "solicitacao"),
    )
    _append(
        fields,
        _first_currency(pages, "valor", (r"Valor[^\n]*(" + CURRENCY_RE + ")",), "solicitacao"),
    )
    cnpj = _last_cnpj(pages)
    if cnpj:
        _append(fields, text_field("cnpj", cnpj, pages[0].number, "solicitacao"))
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def extract_licitacao(pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    fields: list[ExtractedField] = []
    _append(fields, _first_text(pages, "numero", (r"(\d+\s*/\s*\d{4})",), "licitacao"))
    _append(
        fields,
        _first_text(
            pages,
            "modalidade",
            (r"(Preg[aã]o|Concorr[eê]ncia|Dispensa|Convite|Tomada de Pre[cç]os)",),
            "licitacao",
        ),
    )
    _append(fields, _first_date(pages, "data", (r"(\d{2}/\d{2}/\d{4})",), "licitacao"))
    _append(
        fields,
        _first_text(pages, "objeto", (r"OBJETO[:\s]*(.{10,500}?)(?:CL[AÁ]USULA|$)",), "licitacao"),
    )
    identifiers = _identifiers_from_fields(fields)
    return fields, identifiers


def _identifiers_from_fields(fields: list[ExtractedField]) -> list[IdentifierValue]:
    mapping = {
        "empenho": "empenho",
        "liquidacao": "liquidacao",
        "numero": "documento",
        "contrato": "contrato",
        "processo": "processo",
        "processo_licitacao": "processo",
        "chave_acesso": "nfe",
        "documento_fiscal_numero": "documento_fiscal",
        "cnpj": "cnpj",
        "cnpj_emitente": "cnpj",
        "cnpj_destinatario": "cnpj",
        "cnpj_prestador": "cnpj",
        "cnpj_tomador": "cnpj",
        "guia": "guia",
        "nde": "nde",
    }
    found: list[IdentifierValue] = []
    for field in fields:
        scheme = mapping.get(field.name)
        if not scheme:
            continue
        norm = field.norm_value or field.raw_value
        if field.value_type == "currency":
            continue
        if scheme == "documento":
            scheme = "documento"
        found.append(identifier(scheme, field.raw_value, norm, field.confidence))
    return found


EXTRACTORS = {
    "nota_liquidacao": extract_nota_liquidacao,
    "nota_empenho": extract_nota_empenho,
    "nota_anulacao_empenho": extract_nota_anulacao,
    "nfe": extract_nfe,
    "nfse": extract_nfse,
    "cartao_cnpj": extract_cartao_cnpj,
    "ordem_compra_servico": extract_ordem,
    "nota_despesa_extra": extract_nde,
    "relatorio_medicao": extract_relatorio_medicao,
    "boletim_medicao": extract_medicao,
    "contrato": extract_contrato,
    "aditivo": extract_contrato,
    "comprovante_pagamento": extract_comprovante,
    "solicitacao_compra_servico": extract_solicitacao,
    "licitacao": extract_licitacao,
    "guia_iss": lambda pages: extract_guia(pages, "ISS"),
    "guia_irrf": lambda pages: extract_guia(pages, "IRRF"),
    "guia_inss": lambda pages: extract_guia(pages, "INSS"),
}


def extract_document(type_id: str, pages: list[PageInfo]) -> tuple[list[ExtractedField], list[IdentifierValue]]:
    extractor = EXTRACTORS.get(type_id)
    if extractor is None:
        return [], []
    return extractor(pages)


def field_value(fields: list[ExtractedField], name: str) -> str | None:
    field = value_of(fields, name)
    return field.norm_value if field and field.norm_value else None


def parse_document_date(fields: list[ExtractedField], *names: str) -> object | None:
    for name in names:
        field = value_of(fields, name)
        if field and field.norm_value:
            parsed = parse_date_from_text(field.norm_value)
            if parsed:
                return parsed
    return None
