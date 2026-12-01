"""Core data models shared by the engine, CLI and TUI."""

from __future__ import annotations

from dataclasses import dataclass, field
from datetime import date
from decimal import Decimal


@dataclass(slots=True)
class PageInfo:
    number: int
    width_pt: float
    height_pt: float
    rotation: int = 0
    text: str = ""
    text_chars: int = 0
    has_text_layer: bool = False
    ocr_angle: int = 0
    ocr_engine: str = ""
    ocr_confidence: float = 0.0
    image_count: int = 0
    is_blank: bool = False
    image_stddev: float = 0.0
    dark_ratio: float = 0.0


@dataclass(slots=True)
class PageClassification:
    page_number: int
    type_id: str
    confidence: float
    scores: dict[str, int] = field(default_factory=dict)
    reasons: list[str] = field(default_factory=list)


@dataclass(slots=True)
class ExtractedField:
    name: str
    raw_value: str
    norm_value: str = ""
    value_type: str = "text"
    page_number: int | None = None
    confidence: float = 0.0
    extractor: str = ""
    bbox: tuple[float, float, float, float] | None = None


@dataclass(slots=True)
class IdentifierValue:
    scheme: str
    raw_value: str
    norm_value: str
    confidence: float = 0.0


@dataclass(slots=True)
class ValidationResult:
    rule: str
    severity: str
    passed: bool
    message: str = ""


@dataclass(slots=True)
class DocumentProposal:
    type_id: str
    page_numbers: list[int]
    confidence: float = 0.0
    subtype: str | None = None
    status: str = "revisar"
    fields: list[ExtractedField] = field(default_factory=list)
    identifiers: list[IdentifierValue] = field(default_factory=list)
    validations: list[ValidationResult] = field(default_factory=list)

    @property
    def page_start(self) -> int:
        return min(self.page_numbers)

    @property
    def page_end(self) -> int:
        return max(self.page_numbers)


@dataclass(slots=True)
class LinkProposal:
    source_index: int
    target_index: int
    relation: str
    confidence: float
    evidence: str = ""


@dataclass(slots=True)
class BlockResult:
    block_id: int
    page_count: int
    document_count: int
    review_count: int
    documents: list[DocumentProposal] = field(default_factory=list)


@dataclass(slots=True)
class ParsedValue:
    value: Decimal | date | str | None
    confidence: float = 0.0
    raw: str = ""
