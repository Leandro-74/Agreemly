"""Workspace configuration and local paths."""

from __future__ import annotations

import os
import sys
import tomllib
from pathlib import Path

import tomli_w
from platformdirs import user_documents_dir
from pydantic import BaseModel, Field

CONFIG_FILE = "config.toml"
DB_FILE = "agreemly.db"
MODEL_NAMES = (
    "PP-OCRv6_det_small.onnx",
    "PP-OCRv6_rec_small.onnx",
    "ch_ppocr_mobile_v2.0_cls_mobile.onnx",
)


def bundled_model_dir() -> Path | None:
    """Return the models folder bundled with a portable build, if present."""
    candidates: list[Path] = []
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        candidates.append(Path(meipass) / "models")
    candidates.append(Path(sys.executable).resolve().parent / "models")
    for candidate in candidates:
        if all((candidate / name).is_file() for name in MODEL_NAMES):
            return candidate
    return None


class OcrConfig(BaseModel):
    engine: str = "rapidocr"
    dpi: int = 300
    max_workers: int = 4
    min_text_chars: int = 40
    retry_rotations: bool = True
    model_dir: str | None = None


class ReviewConfig(BaseModel):
    auto_approve_threshold: float = 0.88
    min_field_confidence: float = 0.7
    require_validations: bool = True


class ExportConfig(BaseModel):
    template: str = "{convenio}/{parcela}/{tipo}/{nome}.pdf"
    include_original: bool = False


class AppConfig(BaseModel):
    ocr: OcrConfig = Field(default_factory=OcrConfig)
    review: ReviewConfig = Field(default_factory=ReviewConfig)
    export: ExportConfig = Field(default_factory=ExportConfig)


def default_workspace() -> Path:
    override = os.environ.get("AGREEMLY_WORKSPACE")
    if override:
        return Path(override).expanduser()
    return Path(user_documents_dir()).expanduser() / "Agreemly"


class Workspace:
    """A local workspace that holds the database and all generated data."""

    def __init__(self, root: Path) -> None:
        self.root = Path(root).expanduser().resolve()

    @classmethod
    def open(cls, path: str | Path | None = None, *, create: bool = True) -> Workspace:
        workspace = cls(Path(path) if path else default_workspace())
        if create:
            workspace.initialize()
        elif not workspace.root.is_dir():
            raise FileNotFoundError(f"workspace does not exist: {workspace.root}")
        return workspace

    @property
    def db_path(self) -> Path:
        return self.root / DB_FILE

    @property
    def config_path(self) -> Path:
        return self.root / CONFIG_FILE

    @property
    def originals_dir(self) -> Path:
        return self.root / "originals"

    @property
    def blocks_dir(self) -> Path:
        return self.root / "blocks"

    @property
    def exports_dir(self) -> Path:
        return self.root / "exports"

    @property
    def cache_dir(self) -> Path:
        return self.root / "cache"

    @property
    def preview_dir(self) -> Path:
        return self.cache_dir / "preview"

    @property
    def logs_dir(self) -> Path:
        return self.root / "logs"

    def initialize(self) -> None:
        self.root.mkdir(parents=True, exist_ok=True)
        for directory in (
            self.originals_dir,
            self.blocks_dir,
            self.exports_dir,
            self.cache_dir,
            self.preview_dir,
            self.logs_dir,
        ):
            directory.mkdir(parents=True, exist_ok=True)
        if not self.config_path.exists():
            self.save_config(AppConfig())

        from agreemly.core.store.db import Database

        Database(self.db_path).initialize()

    def load_config(self) -> AppConfig:
        if not self.config_path.exists():
            return AppConfig()
        with self.config_path.open("rb") as handle:
            data = tomllib.load(handle)
        return AppConfig.model_validate(data)

    def save_config(self, config: AppConfig) -> None:
        with self.config_path.open("wb") as handle:
            tomli_w.dump(config.model_dump(mode="json", exclude_none=True), handle)
