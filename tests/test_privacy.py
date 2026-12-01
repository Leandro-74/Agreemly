from __future__ import annotations

from pathlib import Path

from scripts.check_privacy import check


def test_privacy_blocks_documents_and_personal_data(tmp_path: Path) -> None:
    (tmp_path / "samples").mkdir()
    (tmp_path / "samples" / "real.pdf").write_bytes(b"%PDF")
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "bad.py").write_text("import requests\n", encoding="utf-8")
    (tmp_path / "docs").mkdir()
    (tmp_path / "docs" / "bad.md").write_text("CNPJ 11.222.333/0001-81", encoding="utf-8")
    (tmp_path / "tests").mkdir()
    (tmp_path / "tests" / "fake.py").write_text("CNPJ 11.222.333/0001-81", encoding="utf-8")
    errors = check(tmp_path)
    assert any("sensitive directory" in error for error in errors)
    assert any("network client" in error for error in errors)
    assert any("CNPJ-like" in error for error in errors)
    assert not any("tests/fake.py" in error for error in errors)


def test_privacy_accepts_synthetic_tests(tmp_path: Path) -> None:
    (tmp_path / "tests").mkdir()
    (tmp_path / "tests" / "fake.py").write_text("CNPJ 11.222.333/0001-81", encoding="utf-8")
    assert check(tmp_path) == []
