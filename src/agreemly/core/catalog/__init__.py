"""Document catalog and page classification."""

from agreemly.core.catalog.registry import (
    classify_page,
    classify_text,
    continuation_score,
    normalize,
    score_types,
)
from agreemly.core.catalog.types import (
    DOCUMENT_TYPES,
    MODALITIES,
    DocumentType,
    all_types,
    folder_for,
    get_type,
    label_for,
    modality_label,
)

__all__ = [
    "DOCUMENT_TYPES",
    "MODALITIES",
    "DocumentType",
    "all_types",
    "classify_page",
    "classify_text",
    "continuation_score",
    "folder_for",
    "get_type",
    "label_for",
    "modality_label",
    "normalize",
    "score_types",
]
