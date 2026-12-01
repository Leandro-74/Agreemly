from __future__ import annotations

import hashlib
from pathlib import Path

from agreemly.core.pdf import PdfSource, image_stats
from tests.helpers import write_pdf


def test_pdf_text_and_split(tmp_path: Path) -> None:
    source = write_pdf(tmp_path / "source.pdf", [["primeira pagina"], ["segunda pagina"]])
    before = hashlib.sha256(source.read_bytes()).hexdigest()
    with PdfSource(source) as pdf:
        assert pdf.page_count == 2
        assert "primeira" in pdf.text(0)
        assert "segunda" in pdf.text(1)
        target = pdf.split([2], tmp_path / "page-2.pdf")
    assert target.is_file()
    assert hashlib.sha256(source.read_bytes()).hexdigest() == before
    with PdfSource(target) as split:
        assert split.page_count == 1
        assert "segunda" in split.text(0)


def test_image_stats_blank_page(tmp_path: Path) -> None:
    from PIL import Image

    image = Image.new("RGB", (100, 100), "white")
    stddev, dark_ratio, blank = image_stats(image)
    assert stddev == 0
    assert dark_ratio == 0
    assert blank is True
