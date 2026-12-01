"""Local RapidOCR engine using ONNX Runtime."""

from __future__ import annotations

import unicodedata
from pathlib import Path
from typing import Any, cast

import numpy as np
from PIL import Image

from agreemly.core.ocr.base import OcrEngine, OcrEngineError, OcrLine, OcrResult

KEYWORDS = (
    "nota",
    "empenho",
    "liquidacao",
    "contrato",
    "medicao",
    "municipio",
    "prefeitura",
    "servico",
    "valor",
    "fornecimento",
    "despesa",
    "orcamentaria",
    "fiscal",
    "recibo",
    "pagamento",
    "convenio",
    "emenda",
    "parcela",
)


def _norm(text: str) -> str:
    text = unicodedata.normalize("NFKD", text)
    text = "".join(char for char in text if not unicodedata.combining(char))
    return text.lower()


def _quality(result: OcrResult) -> float:
    normalized = _norm(result.text)
    keyword_hits = sum(1 for keyword in KEYWORDS if keyword in normalized)
    return len(normalized) * (0.5 + result.confidence) + keyword_hits * 400


class RapidOcrEngine(OcrEngine):
    name = "rapidocr"
    version = "3.x"

    def __init__(self, model_dir: str | Path | None = None) -> None:
        try:
            from rapidocr import RapidOCR
        except ImportError as exc:  # pragma: no cover - dependency is required
            raise OcrEngineError("RapidOCR is not installed") from exc

        params: dict[str, Any] = {"Global.log_level": "error"}
        if model_dir:
            directory = Path(model_dir)
            det = directory / "PP-OCRv6_det_small.onnx"
            rec = directory / "PP-OCRv6_rec_small.onnx"
            cls = directory / "ch_ppocr_mobile_v2.0_cls_mobile.onnx"
            missing = [path.name for path in (det, rec, cls) if not path.is_file()]
            if missing:
                raise OcrEngineError("OCR models are missing: " + ", ".join(missing) + f" (looked in {directory})")
            params.update(
                {
                    "Global.model_root_dir": str(directory),
                    "Det.model_path": str(det),
                    "Rec.model_path": str(rec),
                    "Cls.model_path": str(cls),
                }
            )
        try:
            self._engine = RapidOCR(params=params)
        except Exception as exc:  # pragma: no cover - model/runtime specific
            raise OcrEngineError(f"could not initialize RapidOCR: {exc}") from exc

    def recognize(self, image: Image.Image, *, retry_rotations: bool = True) -> OcrResult:
        best = self._run(image, 0)
        if not retry_rotations:
            return best
        if best.confidence >= 0.94 and len(best.text.strip()) >= 80:
            return best
        for angle in (90, 270, 180):
            candidate = self._run(image.rotate(angle, expand=True), angle)
            if _quality(candidate) > _quality(best):
                best = candidate
        return best

    def _run(self, image: Image.Image, angle: int) -> OcrResult:
        try:
            result = self._engine(np.asarray(image.convert("RGB")))
        except Exception as exc:  # pragma: no cover - runtime specific
            raise OcrEngineError(f"OCR failed: {exc}") from exc
        if result is None:
            return OcrResult(text="", confidence=0.0, angle=angle, engine=self.name, version=self.version)
        payload = cast(Any, result)
        texts = list(payload.txts or [])
        scores = [float(score) for score in (payload.scores or [])]
        boxes = list(payload.boxes) if payload.boxes is not None else []
        lines: list[OcrLine] = []
        for index, text in enumerate(texts):
            score = scores[index] if index < len(scores) else 0.0
            bbox = None
            if index < len(boxes):
                points = np.asarray(boxes[index]).reshape(-1, 2)
                if points.size:
                    bbox = (
                        float(points[:, 0].min()),
                        float(points[:, 1].min()),
                        float(points[:, 0].max()),
                        float(points[:, 1].max()),
                    )
            lines.append(OcrLine(text=str(text), confidence=score, bbox=bbox))
        confidence = sum(scores) / len(scores) if scores else 0.0
        return OcrResult(
            text="\n".join(line.text for line in lines),
            lines=lines,
            confidence=confidence,
            angle=angle,
            engine=self.name,
            version=self.version,
        )
