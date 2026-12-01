"""Deterministic validations for extracted document fields."""

from __future__ import annotations

from decimal import Decimal, InvalidOperation

from agreemly.core.catalog.types import get_type
from agreemly.core.extract.common import validate_cnpj, validate_nfe_key
from agreemly.core.models import ExtractedField, ValidationResult


def _field(fields: list[ExtractedField], name: str) -> ExtractedField | None:
    for field in fields:
        if field.name == name:
            return field
    return None


def _amount(fields: list[ExtractedField], name: str) -> Decimal | None:
    field = _field(fields, name)
    if not field or not field.norm_value:
        return None
    try:
        return Decimal(field.norm_value)
    except InvalidOperation:
        return None


def _is_iso_date(value: str) -> bool:
    parts = value.split("-")
    if len(parts) != 3:
        return False
    try:
        year, month, day = (int(part) for part in parts)
        return 1900 <= year <= 2200 and 1 <= month <= 12 and 1 <= day <= 31
    except ValueError:
        return False


def validate_document(type_id: str, fields: list[ExtractedField]) -> list[ValidationResult]:
    results: list[ValidationResult] = []
    document_type = get_type(type_id)

    for required in document_type.required_fields:
        present = _field(fields, required)
        results.append(
            ValidationResult(
                rule=f"required:{required}",
                severity="erro",
                passed=present is not None and bool(present.norm_value or present.raw_value),
                message="" if present else f"required field missing: {required}",
            )
        )

    for field in fields:
        if field.value_type == "currency":
            amount = _amount(fields, field.name)
            results.append(
                ValidationResult(
                    rule=f"currency:{field.name}",
                    severity="erro",
                    passed=amount is not None and amount >= 0,
                    message="" if amount is not None else f"invalid currency: {field.raw_value}",
                )
            )
        if field.value_type == "date" and field.norm_value:
            results.append(
                ValidationResult(
                    rule=f"date:{field.name}",
                    severity="erro",
                    passed=_is_iso_date(field.norm_value),
                    message="" if _is_iso_date(field.norm_value) else f"invalid date: {field.raw_value}",
                )
            )

    for name in ("cnpj", "cnpj_emitente", "cnpj_destinatario", "cnpj_prestador", "cnpj_tomador"):
        cnpj_field = _field(fields, name)
        if cnpj_field:
            results.append(
                ValidationResult(
                    rule=f"cnpj:{name}",
                    severity="erro",
                    passed=validate_cnpj(cnpj_field.raw_value),
                    message="" if validate_cnpj(cnpj_field.raw_value) else "invalid CNPJ check digits",
                )
            )

    key = _field(fields, "chave_acesso")
    if key:
        results.append(
            ValidationResult(
                rule="nfe:access-key",
                severity="erro",
                passed=validate_nfe_key(key.raw_value),
                message="" if validate_nfe_key(key.raw_value) else "invalid NFe access key",
            )
        )

    gross = _amount(fields, "valor_liquidado")
    retained = _amount(fields, "valor_retido")
    net = _amount(fields, "valor_liquido")
    if gross is not None and retained is not None and net is not None:
        results.append(
            ValidationResult(
                rule="liquidation:net",
                severity="erro",
                passed=abs((gross - retained) - net) <= Decimal("0.02"),
                message="net value does not match gross minus retentions",
            )
        )

    retentions = [
        amount
        for name in ("retencao_inss", "retencao_irrf", "retencao_iss")
        if (amount := _amount(fields, name)) is not None
    ]
    if retained is not None and retentions:
        results.append(
            ValidationResult(
                rule="liquidation:retention-sum",
                severity="aviso",
                passed=abs(sum(retentions) - retained) <= Decimal("0.05"),
                message="retention lines do not add up to the retained total",
            )
        )

    if net is not None:
        results.append(
            ValidationResult(
                rule="liquidation:positive-net",
                severity="erro",
                passed=net > 0,
                message="net value must be positive",
            )
        )

    return results


def has_errors(results: list[ValidationResult]) -> bool:
    return any(not result.passed and result.severity == "erro" for result in results)
