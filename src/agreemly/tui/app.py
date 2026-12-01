"""Textual terminal interface."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

from textual import work
from textual.app import App, ComposeResult
from textual.containers import Horizontal, Vertical
from textual.screen import ModalScreen
from textual.widgets import (
    Button,
    DataTable,
    Footer,
    Header,
    Input,
    Label,
    Select,
    Static,
    TabbedContent,
    TabPane,
)

from agreemly.config import Workspace
from agreemly.core.catalog import MODALITIES, label_for, modality_label
from agreemly.core.export import ExportService
from agreemly.core.pdf import PdfSource
from agreemly.core.pipeline import IngestService
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database


def open_path(path: Path) -> None:
    if sys.platform == "win32":
        os.startfile(str(path))
    elif sys.platform == "darwin":
        subprocess.Popen(["open", str(path)])
    else:
        subprocess.Popen(["xdg-open", str(path)])


class HomePane(Vertical):
    def compose(self) -> ComposeResult:
        yield Static("Carregando...", id="stats")
        with Horizontal(classes="actions"):
            yield Button("Importar bloco", id="home-import", variant="primary")
            yield Button("Atualizar", id="home-refresh")

    def on_mount(self) -> None:
        self.refresh_data()

    def refresh_data(self) -> None:
        stats = repo.get_stats(self.app.database)
        self.query_one("#stats", Static).update(
            "Agreemly — organizador local de convênios\n\n"
            f"Blocos: {stats['blocks']}\n"
            f"Documentos: {stats['documents']}\n"
            f"Pendentes de revisão: {stats['review']}\n"
            f"Convênios cadastrados: {stats['convenios']}"
        )

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "home-import":
            self.app.push_screen(ImportScreen())
        elif event.button.id == "home-refresh":
            self.app.refresh_all()


class BlocksPane(Vertical):
    selected_block: int | None = None

    def compose(self) -> ComposeResult:
        yield DataTable(id="blocks-table", zebra_stripes=True, cursor_type="row")
        with Horizontal(classes="actions"):
            yield Button("Importar bloco", id="blocks-import", variant="primary")
            yield Button("Exportar selecionado", id="blocks-export")
            yield Button("Atualizar", id="blocks-refresh")

    def on_mount(self) -> None:
        self.refresh_data()

    def refresh_data(self) -> None:
        table = self.query_one("#blocks-table", DataTable)
        table.clear(columns=True)
        table.add_columns("ID", "Status", "Páginas", "Documentos", "Revisão", "Arquivo")
        for block in repo.list_blocks(self.app.database):
            table.add_row(
                str(block["id"]),
                str(block["status"]),
                str(block["page_count"]),
                str(block["document_count"]),
                str(block["review_count"]),
                str(block["original_name"]),
                key=str(block["id"]),
            )

    def on_data_table_row_selected(self, event: DataTable.RowSelected) -> None:
        value = event.row_key.value
        if value is not None:
            self.selected_block = int(value)

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "blocks-import":
            self.app.push_screen(ImportScreen())
        elif event.button.id == "blocks-refresh":
            self.app.refresh_all()
        elif event.button.id == "blocks-export":
            if self.selected_block is None:
                self.app.notify("Selecione um bloco na tabela.", severity="warning")
                return
            try:
                paths = ExportService(self.app.workspace).export_block(self.selected_block)
            except Exception as exc:
                self.app.notify(f"Falha ao exportar: {exc}", severity="error")
                return
            self.app.notify(f"{len(paths)} arquivo(s) exportado(s).")
            self.app.refresh_all()


class ReviewPane(Vertical):
    def compose(self) -> ComposeResult:
        yield DataTable(id="review-table", zebra_stripes=True, cursor_type="row")
        with Horizontal(classes="actions"):
            yield Button("Abrir revisão", id="review-open", variant="primary")
            yield Button("Atualizar", id="review-refresh")

    def on_mount(self) -> None:
        self.refresh_data()

    def refresh_data(self) -> None:
        table = self.query_one("#review-table", DataTable)
        table.clear(columns=True)
        table.add_columns("ID", "Bloco", "Tipo", "Páginas", "Confiança", "Status")
        for document in repo.list_documents(self.app.database):
            if document["status"] in ("aprovado", "exportado"):
                continue
            table.add_row(
                str(document["id"]),
                str(document["block_id"]),
                label_for(str(document["type"])),
                f"{document['page_start']}-{document['page_end']}",
                f"{float(document['confidence'] or 0):.2f}",
                str(document["status"]),
                key=str(document["id"]),
            )

    def _selected(self) -> int | None:
        table = self.query_one("#review-table", DataTable)
        if table.cursor_row is None:
            return None
        try:
            value = table.coordinate_to_cell_key(table.cursor_coordinate).row_key.value
            return int(value) if value is not None else None
        except Exception:
            return None

    def on_data_table_row_selected(self, event: DataTable.RowSelected) -> None:
        value = event.row_key.value
        if value is not None:
            self.app.push_screen(DocumentScreen(int(value)))

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "review-refresh":
            self.app.refresh_all()
        elif event.button.id == "review-open":
            document_id = self._selected()
            if document_id is None:
                self.app.notify("Selecione um documento.", severity="warning")
                return
            self.app.push_screen(DocumentScreen(document_id))


class DocumentsPane(Vertical):
    def compose(self) -> ComposeResult:
        yield Input(placeholder="Buscar por texto, número, valor...", id="doc-search")
        yield DataTable(id="documents-table", zebra_stripes=True, cursor_type="row")

    def on_mount(self) -> None:
        self.refresh_data()

    def refresh_data(self, query: str = "") -> None:
        table = self.query_one("#documents-table", DataTable)
        table.clear(columns=True)
        table.add_columns("ID", "Bloco", "Tipo", "Páginas", "Convênio", "Status")
        documents = (
            repo.search_documents(self.app.database, query) if query.strip() else repo.list_documents(self.app.database)
        )
        for document in documents:
            table.add_row(
                str(document["id"]),
                str(document["block_id"]),
                label_for(str(document["type"])),
                f"{document['page_start']}-{document['page_end']}",
                str(document.get("convenio_numero") or "—"),
                str(document["status"]),
                key=str(document["id"]),
            )

    def on_input_submitted(self, event: Input.Submitted) -> None:
        self.refresh_data(event.value)

    def on_data_table_row_selected(self, event: DataTable.RowSelected) -> None:
        value = event.row_key.value
        if value is not None:
            self.app.push_screen(DocumentScreen(int(value)))


class ConveniosPane(Vertical):
    def compose(self) -> ComposeResult:
        yield DataTable(id="convenios-table", zebra_stripes=True, cursor_type="row")
        with Vertical(classes="form"):
            yield Input(placeholder="Número do convênio", id="convenio-numero")
            yield Input(placeholder="Entidade", id="convenio-entidade")
            yield Select(
                [(modality.label_pt, modality.id) for modality in MODALITIES],
                value="outro",
                id="convenio-modalidade",
                allow_blank=False,
            )
            yield Button("Cadastrar convênio", id="convenio-add", variant="primary")

    def on_mount(self) -> None:
        self.refresh_data()

    def refresh_data(self) -> None:
        table = self.query_one("#convenios-table", DataTable)
        table.clear(columns=True)
        table.add_columns("ID", "Número", "Modalidade", "Entidade")
        for convenio in repo.list_convenios(self.app.database):
            table.add_row(
                str(convenio["id"]),
                str(convenio["numero"]),
                modality_label(str(convenio["modalidade"])),
                str(convenio["entidade"]),
                key=str(convenio["id"]),
            )

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id != "convenio-add":
            return
        numero = self.query_one("#convenio-numero", Input).value.strip()
        entidade = self.query_one("#convenio-entidade", Input).value.strip()
        modalidade = str(self.query_one("#convenio-modalidade", Select).value)
        if not numero:
            self.app.notify("Informe o número do convênio.", severity="warning")
            return
        repo.upsert_convenio(
            self.app.database,
            numero=numero,
            modalidade=modalidade,
            entidade=entidade,
        )
        self.query_one("#convenio-numero", Input).value = ""
        self.query_one("#convenio-entidade", Input).value = ""
        self.app.notify("Convênio cadastrado.")
        self.app.refresh_all()


class ImportScreen(ModalScreen[bool]):
    def compose(self) -> ComposeResult:
        convenios = repo.list_convenios(self.app.database)
        options = [("Sem convênio", "0")] + [
            (f"{item['numero']} — {modality_label(str(item['modalidade']))}", str(item["id"])) for item in convenios
        ]
        with Vertical(classes="modal"):
            yield Label("Importar bloco de pagamento")
            yield Input(placeholder="Caminho completo do PDF", id="import-path")
            yield Select(options, value="0", id="import-convenio", allow_blank=False)
            yield Static("Aguardando arquivo...", id="import-progress")
            with Horizontal(classes="actions"):
                yield Button("Processar", id="import-run", variant="primary")
                yield Button("Cancelar", id="import-cancel")

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "import-cancel":
            self.dismiss(False)
            return
        if event.button.id != "import-run":
            return
        raw_path = self.query_one("#import-path", Input).value.strip()
        if not raw_path:
            self.app.notify("Informe o caminho do PDF.", severity="warning")
            return
        path = Path(raw_path).expanduser()
        if not path.is_file():
            self.app.notify("Arquivo não encontrado.", severity="error")
            return
        convenio_value = str(self.query_one("#import-convenio", Select).value)
        convenio_id = int(convenio_value) if convenio_value not in ("0", "Select.BLANK") else None
        self.query_one("#import-run", Button).disabled = True
        self.query_one("#import-progress", Static).update("Processando...")
        self._process(path, convenio_id)

    def _progress(self, stage: str, current: int, total: int) -> None:
        if total:
            self.query_one("#import-progress", Static).update(f"{stage}: {current}/{total}")
        else:
            self.query_one("#import-progress", Static).update(stage)

    @work(thread=True, exclusive=True)
    def _process(self, path: Path, convenio_id: int | None) -> None:
        try:
            service = IngestService(
                self.app.workspace,
                progress=lambda stage, current, total: self.app.call_from_thread(self._progress, stage, current, total),
            )
            result = service.ingest(path, convenio_id=convenio_id)
        except Exception as exc:
            self.app.call_from_thread(self._failed, str(exc))
            return
        self.app.call_from_thread(self._finished, result)

    def _finished(self, result: object) -> None:
        self.app.notify(
            f"Bloco {result.block_id}: {result.document_count} documentos, {result.review_count} para revisão."
        )
        self.dismiss(True)
        self.app.refresh_all()

    def _failed(self, message: str) -> None:
        self.app.notify(f"Falha no processamento: {message}", severity="error")
        self.query_one("#import-run", Button).disabled = False
        self.query_one("#import-progress", Static).update("Falhou.")


class DocumentScreen(ModalScreen[bool]):
    def __init__(self, document_id: int) -> None:
        super().__init__()
        self.document_id = document_id

    def compose(self) -> ComposeResult:
        document = repo.get_document(self.app.database, self.document_id)
        title = "Documento"
        if document:
            title = (
                f"{label_for(str(document['type']))} — bloco {document['block_id']} "
                f"(páginas {document['page_start']}-{document['page_end']})"
            )
        convenios = repo.list_convenios(self.app.database)
        options = [("Sem convênio", "0")] + [
            (f"{item['numero']} — {modality_label(str(item['modalidade']))}", str(item["id"])) for item in convenios
        ]
        current = str(document["convenio_id"]) if document and document.get("convenio_id") else "0"
        with Vertical(classes="modal-wide"):
            yield Label(title, id="document-title")
            yield DataTable(id="document-fields", zebra_stripes=True)
            yield Static("", id="document-meta")
            with Horizontal(classes="actions"):
                yield Label("Convênio:")
                yield Select(options, value=current, id="document-convenio", allow_blank=False)
                yield Label("Parcela:")
                yield Input(placeholder="Ex.: 1", id="document-parcela")
                yield Button("Salvar vínculo", id="document-save-convenio")
            with Horizontal(classes="actions"):
                yield Button("Aprovar", id="document-approve", variant="success")
                yield Button("Revisar", id="document-review", variant="warning")
                yield Button("Abrir PDF", id="document-open")
                yield Button("Fechar", id="document-close")

    def on_mount(self) -> None:
        table = self.query_one("#document-fields", DataTable)
        table.add_columns("Campo", "Valor", "Confiança")
        for field in repo.list_fields(self.app.database, self.document_id):
            table.add_row(
                str(field["name"]),
                str(field["norm_value"] or field["raw_value"]),
                f"{float(field['confidence'] or 0):.2f}",
            )
        document = repo.get_document(self.app.database, self.document_id)
        if document and document.get("payment_id"):
            payment = repo.get_payment(self.app.database, int(str(document["payment_id"])))
            if payment:
                self.query_one("#document-parcela", Input).value = str(payment["parcela"])
        validations = repo.list_validations(self.app.database, self.document_id)
        links = repo.list_links(self.app.database, self.document_id)
        failed = [item for item in validations if not item["passed"]]
        meta = f"Validações com falha: {len(failed)} | Vínculos: {len(links)}"
        if failed:
            meta += "\n" + "\n".join(str(item["message"]) for item in failed[:5])
        self.query_one("#document-meta", Static).update(meta)

    def on_button_pressed(self, event: Button.Pressed) -> None:
        if event.button.id == "document-close":
            self.dismiss(False)
        elif event.button.id == "document-save-convenio":
            value = self.query_one("#document-convenio", Select).value
            convenio_id = None
            if value not in (None, Select.BLANK) and str(value) != "0":
                convenio_id = int(str(value))
            parcela = self.query_one("#document-parcela", Input).value.strip()
            payment_id = None
            if convenio_id is not None and parcela:
                payment_id = repo.find_or_create_payment(self.app.database, convenio_id, parcela)
            repo.assign_document(self.app.database, self.document_id, convenio_id, payment_id)
            repo.add_audit(
                self.app.database,
                "document",
                self.document_id,
                "convenio_assigned",
                after={"convenio_id": convenio_id, "payment_id": payment_id, "parcela": parcela},
            )
            self.app.notify("Convênio atualizado.")
            self.dismiss(True)
            self.app.refresh_all()
        elif event.button.id == "document-approve":
            repo.update_document_status(self.app.database, self.document_id, "aprovado")
            repo.add_audit(self.app.database, "document", self.document_id, "approved")
            self.app.notify("Documento aprovado.")
            self.dismiss(True)
            self.app.refresh_all()
        elif event.button.id == "document-review":
            repo.update_document_status(self.app.database, self.document_id, "revisar")
            repo.add_audit(self.app.database, "document", self.document_id, "marked_for_review")
            self.app.notify("Documento marcado para revisão.")
            self.dismiss(True)
            self.app.refresh_all()
        elif event.button.id == "document-open":
            self._open_pdf()

    def _open_pdf(self) -> None:
        document = repo.get_document(self.app.database, self.document_id)
        if not document:
            return
        block = repo.get_block(self.app.database, int(document["block_id"]))
        if not block:
            return
        original = Path(str(block["original_path"]))
        if not original.is_file():
            original = self.app.workspace.originals_dir / f"{block['sha256']}.pdf"
        page_numbers = repo.get_document_page_numbers(self.app.database, self.document_id)
        if not page_numbers:
            return
        target = self.app.workspace.preview_dir / f"documento-{self.document_id}.pdf"
        try:
            with PdfSource(original) as pdf:
                pdf.split(page_numbers, target)
            open_path(target)
        except Exception as exc:
            self.app.notify(f"Falha ao abrir PDF: {exc}", severity="error")


class AgreemlyApp(App[None]):
    TITLE = "Agreemly"
    SUB_TITLE = "Organizador local de convênios"
    CSS = """
    Screen { layout: vertical; }
    TabbedContent { height: 1fr; }
    TabPane { padding: 1 2; }
    #stats { padding: 1; border: round $primary; height: auto; }
    .actions { height: auto; padding-top: 1; }
    .actions Button { margin-right: 1; }
    .form { height: auto; padding-top: 1; }
    .form Input { margin-bottom: 1; }
    .modal { width: 80%; height: auto; padding: 1 2; background: $surface; border: thick $primary; }
    .modal-wide { width: 95%; height: 90%; padding: 1 2; background: $surface; border: thick $primary; }
    #document-fields { height: 1fr; }
    #document-meta { height: auto; padding-top: 1; }
    #document-convenio { width: 42; }
    #document-parcela { width: 18; }
    """
    BINDINGS = [
        ("i", "import_block", "Importar"),
        ("r", "refresh", "Atualizar"),
        ("q", "quit", "Sair"),
    ]

    def __init__(self, workspace: Workspace) -> None:
        super().__init__()
        self.workspace = workspace
        self.database = Database(workspace.db_path)

    def compose(self) -> ComposeResult:
        yield Header(show_clock=True)
        with TabbedContent(initial="tab-home"):
            with TabPane("Início", id="tab-home"):
                yield HomePane()
            with TabPane("Blocos", id="tab-blocks"):
                yield BlocksPane()
            with TabPane("Revisão", id="tab-review"):
                yield ReviewPane()
            with TabPane("Documentos", id="tab-documents"):
                yield DocumentsPane()
            with TabPane("Convênios", id="tab-convenios"):
                yield ConveniosPane()
        yield Footer()

    def on_mount(self) -> None:
        self.refresh_all()

    def refresh_all(self) -> None:
        for pane_type in (HomePane, BlocksPane, ReviewPane, DocumentsPane, ConveniosPane):
            for pane in self.query(pane_type):
                pane.refresh_data()

    def action_import_block(self) -> None:
        self.push_screen(ImportScreen())

    def action_refresh(self) -> None:
        self.refresh_all()
        self.notify("Dados atualizados.")

    async def action_quit(self) -> None:
        self.exit()


def run_tui(workspace: Workspace) -> None:
    AgreemlyApp(workspace).run()
