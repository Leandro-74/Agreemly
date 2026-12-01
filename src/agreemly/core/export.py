"""Lossless PDF splitting and folder export."""

from __future__ import annotations

import os
import re
from decimal import Decimal, InvalidOperation
from pathlib import Path

from agreemly.config import Workspace
from agreemly.core.catalog import folder_for
from agreemly.core.pdf import PdfSource
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database

INVALID_FILENAME = re.compile(r'[<>:"/\\|?*\x00-\x1f]')
RESERVED_NAMES = {
    "CON",
    "PRN",
    "AUX",
    "NUL",
    *(f"COM{index}" for index in range(1, 10)),
    *(f"LPT{index}" for index in range(1, 10)),
}


def safe_component(value: str, max_length: int = 80) -> str:
    text = INVALID_FILENAME.sub("-", value.strip())
    text = re.sub(r"\s+", " ", text).strip(" .")
    if not text:
        return "_"
    if text.upper().split(".", 1)[0] in RESERVED_NAMES:
        text = f"_{text}"
    return text[:max_length].rstrip(" .") or "_"


def _field_value(fields: list[dict[str, object]], *names: str) -> str | None:
    for name in names:
        for field in fields:
            if field["name"] == name:
                value = field["norm_value"] or field["raw_value"]
                if value:
                    return str(value)
    return None


def _money(value: str | None) -> str | None:
    if not value:
        return None
    try:
        return f"{Decimal(value):.2f}".replace(".", ",")
    except InvalidOperation:
        return None


def _document_name(document: dict[str, object], fields: list[dict[str, object]]) -> str:
    number = _field_value(fields, "numero", "chave_acesso")
    date = _field_value(fields, "data", "data_emissao", "periodo")
    amount = _money(_field_value(fields, "valor_liquido", "valor_total", "valor", "valor_retido"))
    parts = [safe_component(part, 40) for part in (number, date, amount) if part]
    if not parts:
        parts = [f"documento-{document['id']}"]
    return safe_component("_".join(parts), 150)


class ExportService:
    def __init__(self, workspace: Workspace) -> None:
        self.workspace = workspace
        self.config = workspace.load_config()
        self.db = Database(workspace.db_path)

    def export_block(
        self,
        block_id: int,
        destination: str | Path | None = None,
        *,
        include_pending: bool = False,
    ) -> list[Path]:
        block = repo.get_block(self.db, block_id)
        if not block:
            raise ValueError(f"block not found: {block_id}")
        allowed = {"aprovado", "exportado"}
        if include_pending:
            allowed.update({"proposto", "revisar"})
        documents = [
            document for document in repo.list_documents(self.db, block_id=block_id) if document["status"] in allowed
        ]
        if not documents:
            raise ValueError("no documents ready for export")
        original = (
            Path(str(block["original_path"]))
            if block["original_path"]
            else (self.workspace.originals_dir / f"{block['sha256']}.pdf")
        )
        if not original.is_file():
            raise FileNotFoundError(f"original PDF not found: {original}")
        root = Path(destination).expanduser().resolve() if destination else self.workspace.exports_dir
        root.mkdir(parents=True, exist_ok=True)
        exported: list[Path] = []

        with PdfSource(original) as pdf:
            for document in documents:
                page_numbers = repo.get_document_page_numbers(self.db, int(document["id"]))
                if not page_numbers:
                    continue
                fields = repo.list_fields(self.db, int(document["id"]))
                convenio = self._convenio_component(document)
                parcela = self._parcela_component(document)
                tipo = folder_for(str(document["type"]))
                nome = _document_name(document, fields)
                relative = self._relative_path(convenio, parcela, tipo, nome)
                target = root / relative
                if not target.resolve().is_relative_to(root.resolve()):
                    raise ValueError("export path escapes destination")
                target.parent.mkdir(parents=True, exist_ok=True)
                existing_path = document.get("export_path")
                if target.exists() and existing_path != str(target):
                    target = self._collision_path(target, int(document["id"]))
                temp = target.with_name(f".{target.name}.tmp")
                try:
                    pdf.split(page_numbers, temp)
                    os.replace(temp, target)
                finally:
                    if temp.exists():
                        temp.unlink()
                repo.set_document_export_path(self.db, int(document["id"]), str(target))
                exported.append(target)

        if self.config.export.include_original:
            original_target = root / "_blocos" / f"bloco-{block_id}" / safe_component(str(block["original_name"]), 120)
            original_target.parent.mkdir(parents=True, exist_ok=True)
            if not original_target.exists():
                original_target.write_bytes(original.read_bytes())
            exported.append(original_target)
        repo.add_audit(self.db, "block", block_id, "exported", after={"files": len(exported)})
        return exported

    def _convenio_component(self, document: dict[str, object]) -> str:
        convenio_id = document.get("convenio_id")
        if convenio_id:
            convenio = repo.get_convenio(self.db, int(str(convenio_id)))
            if convenio:
                return safe_component(str(convenio["numero"]), 40)
        return "_sem-convenio"

    def _parcela_component(self, document: dict[str, object]) -> str:
        payment_id = document.get("payment_id")
        if payment_id:
            payment = repo.get_payment(self.db, int(str(payment_id)))
            if payment and payment.get("parcela"):
                return safe_component(str(payment["parcela"]), 40)
        return "_sem-parcela"

    def _relative_path(self, convenio: str, parcela: str, tipo: str, nome: str) -> Path:
        template = self.config.export.template
        try:
            rendered = template.format(convenio=convenio, parcela=parcela, tipo=tipo, nome=nome)
        except KeyError:
            rendered = f"{convenio}/{parcela}/{tipo}/{nome}.pdf"
        parts = [part for part in Path(rendered).parts if part not in ("", ".", "..")]
        if not parts:
            parts = [convenio, parcela, tipo, f"{nome}.pdf"]
        if not parts[-1].lower().endswith(".pdf"):
            parts[-1] = f"{parts[-1]}.pdf"
        return Path(*parts)

    @staticmethod
    def _collision_path(target: Path, document_id: int) -> Path:
        candidate = target.with_name(f"{target.stem}-{document_id}{target.suffix}")
        counter = 2
        while candidate.exists():
            candidate = target.with_name(f"{target.stem}-{document_id}-{counter}{target.suffix}")
            counter += 1
        return candidate
