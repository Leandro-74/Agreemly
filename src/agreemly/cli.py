"""Command line interface."""

from __future__ import annotations

import sqlite3
import sys
from pathlib import Path
from typing import Annotated

import typer

from agreemly import __version__
from agreemly.config import Workspace, bundled_model_dir, default_workspace
from agreemly.core.catalog import MODALITIES
from agreemly.core.export import ExportService
from agreemly.core.pipeline import IngestService
from agreemly.core.store import repositories as repo
from agreemly.core.store.db import Database

app = typer.Typer(
    name="agreemly",
    help="Local document organizer for Brazilian public agreements.",
    no_args_is_help=False,
    invoke_without_command=True,
)


def _workspace(ctx: typer.Context, *, create: bool = True) -> Workspace:
    path = ctx.obj if isinstance(ctx.obj, Path) else default_workspace()
    return Workspace.open(path, create=create)


@app.callback()
def callback(
    ctx: typer.Context,
    workspace: Annotated[
        Path | None,
        typer.Option("--workspace", "-w", help="Workspace folder.", envvar="AGREEMLY_WORKSPACE"),
    ] = None,
) -> None:
    ctx.obj = workspace.expanduser().resolve() if workspace else None
    if ctx.invoked_subcommand is None:
        _run_tui(ctx)


def _run_tui(ctx: typer.Context) -> None:
    from agreemly.tui.app import run_tui

    run_tui(_workspace(ctx))


@app.command()
def doctor(ctx: typer.Context) -> None:
    """Check the local environment, database and OCR models."""
    typer.echo(f"agreemly {__version__}")
    typer.echo(f"python {sys.version.split()[0]}")
    typer.echo(f"sqlite {sqlite3.sqlite_version}")
    workspace = _workspace(ctx)
    database = Database(workspace.db_path)
    typer.echo(f"workspace {workspace.root}")
    typer.echo(f"database {workspace.db_path}")
    typer.echo(f"fts5 {'ok' if database.has_fts5() else 'missing'}")
    for name in ("pypdfium2", "pypdf", "rapidocr", "textual"):
        try:
            module = __import__(name)
            version = getattr(module, "__version__", "unknown")
            typer.echo(f"{name} {version}")
        except Exception as exc:
            typer.echo(f"{name} missing ({exc})")
    config = workspace.load_config()
    configured = Path(config.ocr.model_dir) if config.ocr.model_dir else None
    model_dir = configured or bundled_model_dir()
    if model_dir:
        typer.echo(f"ocr models {model_dir} {'ok' if model_dir.is_dir() else 'missing'}")
    else:
        typer.echo("ocr models using the RapidOCR package defaults")
    typer.echo("network not used at runtime")


@app.command("init")
def init_workspace(
    ctx: typer.Context,
    path: Annotated[Path | None, typer.Argument(help="Workspace folder.")] = None,
) -> None:
    """Create a workspace folder."""
    target = path or (ctx.obj if isinstance(ctx.obj, Path) else default_workspace())
    workspace = Workspace.open(target, create=True)
    typer.echo(f"workspace ready: {workspace.root}")


@app.command("ingest")
def ingest(
    ctx: typer.Context,
    pdf: Annotated[Path, typer.Argument(help="Scanned block PDF.")],
    convenio: Annotated[int | None, typer.Option("--convenio", help="Convenio id.")] = None,
    payment: Annotated[int | None, typer.Option("--payment", help="Payment id.")] = None,
) -> None:
    """Process a block PDF without opening the TUI."""
    workspace = _workspace(ctx)
    service = IngestService(workspace, progress=_print_progress)
    result = service.ingest(pdf, convenio_id=convenio, payment_id=payment)
    typer.echo(
        f"block {result.block_id}: {result.page_count} pages, "
        f"{result.document_count} documents, {result.review_count} to review"
    )
    for document in result.documents:
        typer.echo(
            f"  p{document.page_start:02d}-{document.page_end:02d} "
            f"{document.type_id} confidence={document.confidence:.2f} status={document.status}"
        )


def _print_progress(stage: str, current: int, total: int) -> None:
    if total and (current == total or current % 10 == 0):
        typer.echo(f"{stage} {current}/{total}")


@app.command("list")
def list_items(ctx: typer.Context) -> None:
    """List blocks and their document counts."""
    workspace = _workspace(ctx)
    database = Database(workspace.db_path)
    blocks = repo.list_blocks(database)
    if not blocks:
        typer.echo("no blocks")
        return
    for block in blocks:
        typer.echo(
            f"{block['id']:>4}  {block['status']:<12} "
            f"{block['page_count']:>3} pages  {block['document_count']:>3} docs  "
            f"{block['review_count']:>3} review  {block['original_name']}"
        )


@app.command("export")
def export_block(
    ctx: typer.Context,
    block_id: Annotated[int, typer.Argument(help="Block id.")],
    destination: Annotated[Path | None, typer.Option("--to", help="Destination folder.")] = None,
    include_pending: Annotated[
        bool, typer.Option("--include-pending", help="Export documents that are not approved.")
    ] = False,
) -> None:
    """Export approved documents from a block."""
    workspace = _workspace(ctx)
    paths = ExportService(workspace).export_block(block_id, destination, include_pending=include_pending)
    for path in paths:
        typer.echo(str(path))


convenio_app = typer.Typer(help="Manage convenios.")
app.add_typer(convenio_app, name="convenio")


@convenio_app.command("add")
def convenio_add(
    ctx: typer.Context,
    numero: Annotated[str, typer.Argument(help="Convenio number.")],
    modalidade: Annotated[str, typer.Option("--modalidade", help="Modality id.")] = "outro",
    entidade: Annotated[str, typer.Option("--entidade", help="Entity name.")] = "",
) -> None:
    """Register or update a convenio."""
    if modalidade not in {item.id for item in MODALITIES}:
        raise typer.BadParameter(f"unknown modality: {modalidade}")
    workspace = _workspace(ctx)
    database = Database(workspace.db_path)
    convenio_id = repo.upsert_convenio(database, numero=numero, modalidade=modalidade, entidade=entidade)
    typer.echo(f"convenio {convenio_id}")


@convenio_app.command("list")
def convenio_list(ctx: typer.Context) -> None:
    """List registered convenios."""
    workspace = _workspace(ctx)
    database = Database(workspace.db_path)
    for convenio in repo.list_convenios(database):
        typer.echo(f"{convenio['id']:>4}  {convenio['numero']:<20} {convenio['modalidade']:<24} {convenio['entidade']}")


def main() -> None:
    app()


if __name__ == "__main__":
    main()
