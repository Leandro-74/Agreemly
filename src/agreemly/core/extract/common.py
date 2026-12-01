"""Shared extraction helpers: normalization, parsers and validators."""

from __future__ import annotations

import re
from datetime import date, datetime
from decimal import Decimal, InvalidOperation

from agreemly.core.catalog.registry import normalize
from agreemly.core.models import ExtractedField, IdentifierValue

CURRENCY_RE = r"(?<![\d.,])(?:R\$\s*)?-?\d{1,3}(?:\.\d{3})*,\d{2,3}(?![\d.,])"
DATE_RE = r"\d{1,2}/\d{1,2}/\d{2,4}"
CNPJ_RE = r"\d{2}\.\d{3}\.\d{3}/\d{4}-\d{2}"
CPF_RE = r"\d{3}\.\d{3}\.\d{3}-\d{2}"


def digits(value: str) -> str:
    return re.sub(r"\D", "", value)


def parse_brl(value: str) -> Decimal | None:
    text = value.strip()
    text = re.sub(r"[^\d,.\-]", "", text)
    if not text:
        return None
    negative = text.startswith("-")
    text = text.replace("-", "")
    if "," in text:
        text = text.replace(".", "").replace(",", ".")
    elif text.count(".") == 1 and len(text.split(".", 1)[1]) == 2:
        pass
    else:
        text = text.replace(".", "")
    try:
        amount = Decimal(text)
    except InvalidOperation:
        return None
    if negative:
        amount = -amount
    return amount.quantize(Decimal("0.01"))


def parse_date(value: str) -> date | None:
    text = value.strip()
    for fmt in ("%d/%m/%Y", "%d/%m/%y", "%Y-%m-%d", "%d-%m-%Y"):
        try:
            parsed = datetime.strptime(text, fmt)
            if parsed.year < 100:
                parsed = parsed.replace(year=parsed.year + 2000)
            return parsed.date()
        except ValueError:
            continue
    return None


def parse_date_from_text(value: str) -> date | None:
    match = re.search(DATE_RE, value)
    return parse_date(match.group(0)) if match else None


def validate_cnpj(value: str) -> bool:
    numbers = digits(value)
    if len(numbers) != 14 or len(set(numbers)) == 1:
        return False
    weights_one = [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
    weights_two = [6] + weights_one
    for weights, digit_index in ((weights_one, 12), (weights_two, 13)):
        total = sum(int(numbers[index]) * weights[index] for index in range(digit_index))
        remainder = total % 11
        expected = 0 if remainder < 2 else 11 - remainder
        if int(numbers[digit_index]) != expected:
            return False
    return True


def validate_cpf(value: str) -> bool:
    numbers = digits(value)
    if len(numbers) != 11 or len(set(numbers)) == 1:
        return False
    for digit_index in (9, 10):
        total = sum(int(numbers[index]) * (digit_index + 1 - index) for index in range(digit_index))
        remainder = (total * 10) % 11
        expected = 0 if remainder == 10 else remainder
        if int(numbers[digit_index]) != expected:
            return False
    return True


def format_cnpj(value: str) -> str:
    numbers = digits(value)
    if len(numbers) != 14:
        return value
    return f"{numbers[:2]}.{numbers[2:5]}.{numbers[5:8]}/{numbers[8:12]}-{numbers[12:]}"


def format_cpf(value: str) -> str:
    numbers = digits(value)
    if len(numbers) != 11:
        return value
    return f"{numbers[:3]}.{numbers[3:6]}.{numbers[6:9]}-{numbers[9:]}"


def extract_cnpjs(text: str) -> list[str]:
    found: list[str] = []
    for match in re.finditer(CNPJ_RE, text):
        if validate_cnpj(match.group(0)) and match.group(0) not in found:
            found.append(match.group(0))
    if not found:
        for match in re.finditer(r"(?<!\d)\d{14}(?!\d)", text):
            if validate_cnpj(match.group(0)) and format_cnpj(match.group(0)) not in found:
                found.append(format_cnpj(match.group(0)))
    return found


def extract_cpfs(text: str) -> list[str]:
    found: list[str] = []
    for match in re.finditer(CPF_RE, text):
        if validate_cpf(match.group(0)) and match.group(0) not in found:
            found.append(match.group(0))
    return found


def nfe_key_digits(text: str) -> str | None:
    for match in re.finditer(r"(?:\d[\s.]*){44}", text):
        candidate = digits(match.group(0))
        if len(candidate) == 44 and validate_nfe_key(candidate):
            return candidate
    return None


def validate_nfe_key(key: str) -> bool:
    numbers = digits(key)
    if len(numbers) != 44 or len(set(numbers)) == 1:
        return False
    total = 0
    weight = 2
    for char in reversed(numbers[:43]):
        total += int(char) * weight
        weight = 2 if weight == 9 else weight + 1
    remainder = total % 11
    expected = 0 if remainder < 2 else 11 - remainder
    return int(numbers[43]) == expected


def nfe_key_parts(key: str) -> dict[str, str]:
    numbers = digits(key)
    if len(numbers) != 44:
        return {}
    return {
        "uf": numbers[0:2],
        "aamm": numbers[2:6],
        "cnpj": format_cnpj(numbers[6:20]),
        "modelo": numbers[20:22],
        "serie": numbers[22:25],
        "numero": numbers[25:34],
        "emissao": numbers[34],
        "codigo": numbers[35:43],
        "dv": numbers[43],
    }


def find_labeled(
    text: str, labels: tuple[str, ...], value_pattern: str, *, lookahead: int = 2
) -> tuple[str, str] | None:
    normalized = normalize(text)
    lines = normalized.splitlines()
    label_set = tuple(normalize(label) for label in labels)
    pattern = re.compile(value_pattern, re.IGNORECASE)
    for index, line in enumerate(lines):
        for label in label_set:
            if label not in line:
                continue
            same_line = line.split(label, 1)[1]
            match = pattern.search(same_line)
            if match:
                return match.group(0), line
            for offset in range(1, lookahead + 1):
                if index + offset >= len(lines):
                    break
                candidate = lines[index + offset]
                match = pattern.search(candidate)
                if match:
                    return match.group(0), candidate
    return None


def find_regex(text: str, pattern: str) -> str | None:
    match = re.search(pattern, text, re.IGNORECASE)
    return match.group(0) if match else None


def currency_field(
    name: str,
    raw: str | None,
    page_number: int,
    extractor: str,
    confidence: float = 0.9,
) -> ExtractedField | None:
    if not raw:
        return None
    amount = parse_brl(raw)
    if amount is None:
        return ExtractedField(
            name=name,
            raw_value=raw,
            value_type="currency",
            page_number=page_number,
            confidence=0.4,
            extractor=extractor,
        )
    return ExtractedField(
        name=name,
        raw_value=raw,
        norm_value=str(amount),
        value_type="currency",
        page_number=page_number,
        confidence=confidence,
        extractor=extractor,
    )


def date_field(
    name: str,
    raw: str | None,
    page_number: int,
    extractor: str,
    confidence: float = 0.9,
) -> ExtractedField | None:
    if not raw:
        return None
    parsed = parse_date_from_text(raw)
    if parsed is None:
        return ExtractedField(
            name=name,
            raw_value=raw,
            value_type="date",
            page_number=page_number,
            confidence=0.4,
            extractor=extractor,
        )
    return ExtractedField(
        name=name,
        raw_value=raw,
        norm_value=parsed.isoformat(),
        value_type="date",
        page_number=page_number,
        confidence=confidence,
        extractor=extractor,
    )


def text_field(
    name: str,
    raw: str | None,
    page_number: int,
    extractor: str,
    confidence: float = 0.8,
) -> ExtractedField | None:
    if not raw or not raw.strip():
        return None
    value = re.sub(r"\s+", " ", raw).strip()
    return ExtractedField(
        name=name,
        raw_value=value,
        norm_value=value,
        value_type="text",
        page_number=page_number,
        confidence=confidence,
        extractor=extractor,
    )


def identifier(scheme: str, raw: str, norm: str | None = None, confidence: float = 0.9) -> IdentifierValue:
    return IdentifierValue(
        scheme=scheme,
        raw_value=raw,
        norm_value=norm or digits(raw),
        confidence=confidence,
    )


def common_identifiers(text: str) -> list[IdentifierValue]:
    found: list[IdentifierValue] = []
    for cnpj in extract_cnpjs(text):
        found.append(identifier("cnpj", cnpj, digits(cnpj)))
    key = nfe_key_digits(text)
    if key:
        found.append(identifier("nfe", key, key))
    return found


def value_of(fields: list[ExtractedField], name: str) -> ExtractedField | None:
    for field in fields:
        if field.name == name:
            return field
    return None
