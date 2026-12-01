from __future__ import annotations

from pathlib import Path

import pytest

from agreemly.config import Workspace
from agreemly.core.pipeline import IngestService
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database
from agreemly.tui.app import AgreemlyApp, DocumentScreen
from tests.helpers import synthetic_pages, write_pdf
from tests.test_pipeline import FailingOcr


@pytest.mark.asyncio
async def test_tui_shows_catalog_and_document(tmp_path: Path) -> None:
    source = write_pdf(tmp_path / "block.pdf", synthetic_pages())
    workspace = Workspace.open(tmp_path / "workspace")
    result = IngestService(workspace, ocr_engine=FailingOcr()).ingest(source)
    database = Database(workspace.db_path)
    repo.upsert_convenio(database, numero="001/2026", modalidade="emenda_impositiva")
    app = AgreemlyApp(workspace)
    async with app.run_test(size=(140, 45)) as pilot:
        await pilot.pause()
        assert app.query_one("#blocks-table").row_count == 1
        assert app.query_one("#documents-table").row_count == 6
        assert app.query_one("#convenios-table").row_count == 1
        await app.push_screen(DocumentScreen(1))
        await pilot.pause()
        assert app.screen.query_one("#document-fields").row_count > 0
        assert "Nota de Liquidação" in str(app.screen.query_one("#document-title").render())
        app.screen.query_one("#document-convenio").value = "1"
        app.screen.query_one("#document-parcela").value = "1"
        await pilot.pause()
        await pilot.click("#document-save-convenio")
        await pilot.pause()
        document = repo.get_document(database, 1)
        assert document["convenio_id"] == 1
        assert document["payment_id"] is not None
        assert repo.get_payment(database, document["payment_id"])["parcela"] == "1"
    assert result.document_count == 6
