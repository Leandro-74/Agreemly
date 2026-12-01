#!/usr/bin/env python3
"""Copy the RapidOCR models into models/ for the portable build."""

from __future__ import annotations

import hashlib
import shutil
from pathlib import Path

MODEL_NAMES = (
    "PP-OCRv6_det_small.onnx",
    "PP-OCRv6_rec_small.onnx",
    "ch_ppocr_mobile_v2.0_cls_mobile.onnx",
)


def main() -> int:
    import rapidocr
    from PIL import Image
    from rapidocr import RapidOCR

    root = Path(__file__).resolve().parent.parent
    target = root / "models"
    target.mkdir(parents=True, exist_ok=True)
    package_models = Path(rapidocr.__file__).parent / "models"
    if not all((package_models / name).is_file() for name in MODEL_NAMES):
        # Build-time only: the first inference downloads the pinned models.
        RapidOCR()(Image.new("RGB", (64, 64), "white"))
    for name in MODEL_NAMES:
        source = package_models / name
        if not source.is_file():
            raise FileNotFoundError(f"model not found: {source}")
        shutil.copyfile(source, target / name)
    checksums = []
    for name in MODEL_NAMES:
        digest = hashlib.sha256((target / name).read_bytes()).hexdigest()
        checksums.append(f"{digest}  {name}")
    (target / "CHECKSUMS.txt").write_text("\n".join(checksums) + "\n", encoding="utf-8")
    print(f"models ready in {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
