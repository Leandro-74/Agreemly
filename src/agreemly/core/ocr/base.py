"""OCR engine contracts."""

from __future__ import annotations

from dataclasses import dataclass, field

from PIL import Image


@dataclass(slots=True)
class OcrLine:
    text: str
    confidence: float
    bbox: tuple[float, float, float, float] | None = None


@dataclass(slots=True)
class OcrResult:
    text: str
    lines: list[OcrLine] = field(default_factory=list)
    confidence: float = 0.0
    angle: int = 0
    engine: str = ""
    version: str = ""


class OcrEngineError(RuntimeError):
    pass


class OcrEngine:
    name = "base"
    version = "0"

    def recognize(self, image: Image.Image, *, retry_rotations: bool = True) -> OcrResult:
        raise NotImplementedError
