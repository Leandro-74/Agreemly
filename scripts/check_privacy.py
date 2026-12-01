#!/usr/bin/env python3
"""Fail when tracked files contain documents, real personal data or network clients."""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

DOCUMENT_SUFFIXES = {
    ".pdf",
    ".png",
    ".jpg",
    ".jpeg",
    ".tif",
    ".tiff",
    ".bmp",
    ".webp",
    ".db",
    ".sqlite",
    ".sqlite3",
    ".onnx",
}
TEXT_SUFFIXES = {".py", ".md", ".toml", ".txt", ".yaml", ".yml", ".json", ".sql", ".ps1", ".sh"}
SENSITIVE_DIRS = {"samples", "workspace", "data", "originals", "exports", "cache", "logs", "models"}
CNPJ_PATTERN = re.compile(r"\b\d{2}\.\d{3}\.\d{3}/\d{4}-\d{2}\b")
CPF_PATTERN = re.compile(r"\b\d{3}\.\d{3}\.\d{3}-\d{2}\b")
NETWORK_PATTERN = re.compile(r"\b(?:requests|httpx|aiohttp|urllib\.request|socket)\b")


def tracked_files(root: Path) -> list[Path]:
    if (root / ".git").exists():
        result = subprocess.run(["git", "ls-files"], cwd=root, capture_output=True, text=True, check=False)
        if result.returncode == 0:
            return [root / line for line in result.stdout.splitlines() if line]
    return [
        path
        for path in root.rglob("*")
        if path.is_file()
        and ".git" not in path.parts
        and ".venv" not in path.parts
        and "build" not in path.parts
        and "dist" not in path.parts
    ]


def check(root: Path) -> list[str]:
    errors: list[str] = []
    for path in tracked_files(root):
        relative = path.relative_to(root)
        if relative.parts and relative.parts[0] in SENSITIVE_DIRS:
            errors.append(f"tracked sensitive directory: {relative}")
            continue
        if path.suffix.lower() in DOCUMENT_SUFFIXES:
            errors.append(f"tracked binary document: {relative}")
            continue
        if path.suffix.lower() not in TEXT_SUFFIXES:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            errors.append(f"non UTF-8 text file: {relative}")
            continue
        if "tests" in relative.parts:
            continue
        if CNPJ_PATTERN.search(text):
            errors.append(f"CNPJ-like value in {relative}")
        if CPF_PATTERN.search(text):
            errors.append(f"CPF-like value in {relative}")
        if relative.parts and relative.parts[0] == "src" and NETWORK_PATTERN.search(text):
            errors.append(f"network client reference in {relative}")
    return errors


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    errors = check(root)
    if errors:
        for error in errors:
            print(f"privacy: {error}", file=sys.stderr)
        return 1
    print("privacy: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
