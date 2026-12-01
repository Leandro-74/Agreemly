from __future__ import annotations

from pathlib import Path

from PIL import Image

from agreemly.config import Workspace
from agreemly.core.export import ExportService
from agreemly.core.ocr.base import OcrEngine, OcrResult
from agreemly.core.pipeline import IngestService
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database
from tests.helpers import synthetic_pages, write_pdf


class FailingOcr(OcrEngine):
    name = "test"
    version = "0"

    def __init__(self) -> None:
        self.calls = 0

    def recognize(self, image: Image.Image, *, retry_rotations: bool = True) -> OcrResult:
        self.calls += 1
        raise AssertionError("OCR must not run for a PDF with a text layer")


def test_pipeline_end_to_end_with_text_layer(tmp_path: Path) -> None:
    source = write_pdf(tmp_path / "block.pdf", synthetic_pages())
    workspace = Workspace.open(tmp_path / "workspace")
    ocr = FailingOcr()
    service = IngestService(workspace, ocr_engine=ocr)
    result = service.ingest(source)
    assert ocr.calls == 0
    assert result.page_count == 6
    assert result.document_count == 6
    assert result.review_count == 0
    database = Database(workspace.db_path)
    documents = repo.list_documents(database, block_id=result.block_id)
    assert [document["type"] for document in documents] == [
        "nota_liquidacao",
        "nota_empenho",
        "nfse",
        "nota_despesa_extra",
        "comprovante_pagamento",
        "nfe",
    ]
    assert all(document["status"] == "aprovado" for document in documents)
    assert repo.list_links(database)
    assert repo.search_documents(database, "FORNECEDOR TESTE")
    again = service.ingest(source)
    assert again.block_id == result.block_id
    assert len(repo.list_documents(database, block_id=result.block_id)) == 6


def test_export_splits_approved_documents(tmp_path: Path) -> None:
    source = write_pdf(tmp_path / "block.pdf", synthetic_pages())
    workspace = Workspace.open(tmp_path / "workspace")
    service = IngestService(workspace, ocr_engine=FailingOcr())
    result = service.ingest(source)
    exported = ExportService(workspace).export_block(result.block_id)
    assert len(exported) == 6
    assert all(path.is_file() for path in exported)
    assert all(path.suffix == ".pdf" for path in exported)
    assert all(path.is_relative_to(workspace.exports_dir) for path in exported)
