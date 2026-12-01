from __future__ import annotations

from pathlib import Path

from typer.testing import CliRunner

from agreemly.cli import app

runner = CliRunner()


def test_doctor_and_init(tmp_path: Path) -> None:
    workspace = tmp_path / "workspace"
    result = runner.invoke(app, ["-w", str(workspace), "doctor"])
    assert result.exit_code == 0, result.output
    assert "fts5 ok" in result.output
    assert "network not used at runtime" in result.output
    result = runner.invoke(app, ["init", str(tmp_path / "other")])
    assert result.exit_code == 0
    assert (tmp_path / "other" / "agreemly.db").is_file()


def test_convenio_commands(tmp_path: Path) -> None:
    workspace = tmp_path / "workspace"
    result = runner.invoke(
        app,
        ["-w", str(workspace), "convenio", "add", "001/2026", "--modalidade", "emenda_impositiva"],
    )
    assert result.exit_code == 0, result.output
    assert "convenio 1" in result.output
    result = runner.invoke(app, ["-w", str(workspace), "convenio", "list"])
    assert result.exit_code == 0
    assert "001/2026" in result.output
    result = runner.invoke(app, ["-w", str(workspace), "list"])
    assert result.exit_code == 0
    assert "no blocks" in result.output
