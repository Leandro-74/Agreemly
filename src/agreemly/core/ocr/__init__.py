"""OCR engines."""

from agreemly.core.ocr.base import OcrEngine, OcrEngineError, OcrLine, OcrResult
from agreemly.core.ocr.rapid import RapidOcrEngine

__all__ = ["OcrEngine", "OcrEngineError", "OcrLine", "OcrResult", "RapidOcrEngine"]
