from __future__ import annotations

from pathlib import Path

from agreemly.config import AppConfig, Workspace
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database


def test_workspace_initializes_database_and_config(tmp_path: Path) -> None:
    workspace = Workspace.open(tmp_path / "workspace")
    assert workspace.db_path.is_file()
    assert workspace.config_path.is_file()
    assert workspace.originals_dir.is_dir()
    assert workspace.exports_dir.is_dir()
    database = Database(workspace.db_path)
    assert database.has_fts5()
    assert repo.get_stats(database) == {"blocks": 0, "documents": 0, "review": 0, "convenios": 0}


def test_config_round_trip_without_none_values(tmp_path: Path) -> None:
    workspace = Workspace.open(tmp_path / "workspace")
    config = workspace.load_config()
    config.ocr.dpi = 200
    workspace.save_config(config)
    loaded = workspace.load_config()
    assert loaded.ocr.dpi == 200
    assert "None" not in workspace.config_path.read_text(encoding="utf-8")


def test_convenio_and_payment_registry(tmp_path: Path) -> None:
    workspace = Workspace.open(tmp_path / "workspace")
    database = Database(workspace.db_path)
    convenio_id = repo.upsert_convenio(
        database, numero="001/2026", modalidade="emenda_impositiva", entidade="Entidade Teste"
    )
    assert convenio_id > 0
    assert repo.list_convenios(database)[0]["numero"] == "001/2026"
    payment_id = repo.create_payment(database, convenio_id, "1", "2026-01-01", "100.00")
    assert repo.get_payment(database, payment_id)["parcela"] == "1"


def test_app_config_defaults() -> None:
    config = AppConfig()
    assert config.review.auto_approve_threshold == 0.88
    assert config.ocr.engine == "rapidocr"
