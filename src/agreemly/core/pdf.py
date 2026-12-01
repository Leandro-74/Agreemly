"""PDF inspection, rendering and lossless page extraction."""

from __future__ import annotations

from pathlib import Path
from typing import Any, cast

import numpy as np
import pypdfium2 as pdfium
from PIL import Image
from pypdf import PdfReader, PdfWriter
from pypdf.generic import IndirectObject


class PdfError(RuntimeError):
    pass


class PdfSource:
    """A read-only PDF source. The original file is never modified."""

    def __init__(self, path: str | Path) -> None:
        self.path = Path(path)
        if not self.path.is_file():
            raise PdfError(f"PDF not found: {self.path}")
        try:
            self._pdf = pdfium.PdfDocument(str(self.path))
        except Exception as exc:  # pragma: no cover - depends on PDFium messages
            raise PdfError(f"could not open PDF: {exc}") from exc
        try:
            self._reader = PdfReader(str(self.path))
        except Exception as exc:  # pragma: no cover
            self._pdf.close()
            raise PdfError(f"could not read PDF structure: {exc}") from exc
        if self._reader.is_encrypted:
            try:
                if not self._reader.decrypt(""):
                    raise PdfError("encrypted PDF requires a password")
            except Exception as exc:
                self._pdf.close()
                raise PdfError("encrypted PDF requires a password") from exc

    def __enter__(self) -> PdfSource:
        return self

    def __exit__(self, *args: object) -> None:
        self.close()

    def close(self) -> None:
        self._pdf.close()

    @property
    def page_count(self) -> int:
        return len(self._pdf)

    def page_size(self, index: int) -> tuple[float, float, int]:
        page = self._pdf[index]
        try:
            width, height = page.get_size()
            rotation = int(page.get_rotation()) if hasattr(page, "get_rotation") else 0
        finally:
            page.close()
        return float(width), float(height), rotation

    def text(self, index: int) -> str:
        page = self._pdf[index]
        try:
            textpage = page.get_textpage()
            try:
                return textpage.get_text_range()
            finally:
                textpage.close()
        except Exception:
            return ""
        finally:
            page.close()

    def image_count(self, index: int) -> int:
        try:
            page = self._reader.pages[index]
            resources = page.get("/Resources")
            if isinstance(resources, IndirectObject):
                resources = resources.get_object()
            if not resources:
                return 0
            xobjects = cast(Any, resources).get("/XObject")
            if isinstance(xobjects, IndirectObject):
                xobjects = xobjects.get_object()
            if not xobjects:
                return 0
            count = 0
            for value in cast(Any, xobjects).values():
                obj = value.get_object() if isinstance(value, IndirectObject) else value
                if cast(Any, obj).get("/Subtype") == "/Image":
                    count += 1
            return count
        except Exception:
            return 0

    def render(self, index: int, dpi: int = 300) -> Image.Image:
        page = self._pdf[index]
        try:
            bitmap = page.render(scale=dpi / 72.0)
            try:
                return bitmap.to_pil().convert("RGB")
            finally:
                bitmap.close()
        finally:
            page.close()

    def split(self, page_numbers: list[int], destination: str | Path) -> Path:
        destination = Path(destination)
        destination.parent.mkdir(parents=True, exist_ok=True)
        writer = PdfWriter()
        for number in page_numbers:
            if number < 1 or number > self.page_count:
                raise PdfError(f"page number out of range: {number}")
            writer.add_page(self._reader.pages[number - 1])
        with destination.open("wb") as handle:
            writer.write(handle)
        return destination


def image_stats(image: Image.Image) -> tuple[float, float, bool]:
    """Return grayscale standard deviation, dark-pixel ratio and blank flag."""
    gray = image.convert("L")
    array = np.asarray(gray, dtype=np.uint8)
    stddev = float(array.std())
    dark_ratio = float((array < 128).mean())
    blank = stddev < 6.0 and dark_ratio < 0.01
    return stddev, dark_ratio, blank
