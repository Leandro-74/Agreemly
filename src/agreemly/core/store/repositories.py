"""Repository functions for the SQLite catalog."""

from __future__ import annotations

import json
import re
import sqlite3
from datetime import UTC, datetime
from typing import Any

from agreemly.core.models import (
    DocumentProposal,
    ExtractedField,
    IdentifierValue,
    LinkProposal,
    PageInfo,
    ValidationResult,
)
from agreemly.core.store.db import Database


def utc_now() -> str:
    return datetime.now(UTC).isoformat(timespec="seconds")


def _lastrowid(cursor: sqlite3.Cursor) -> int:
    if cursor.lastrowid is None:
        raise RuntimeError("insert did not return an id")
    return int(cursor.lastrowid)


def _dict(row: sqlite3.Row | None) -> dict[str, Any] | None:
    return dict(row) if row is not None else None


def upsert_convenio(
    db: Database,
    numero: str,
    modalidade: str = "outro",
    entidade: str = "",
    vigencia_inicio: str | None = None,
    vigencia_fim: str | None = None,
    notes: str = "",
) -> int:
    now = utc_now()
    with db.transaction() as connection:
        row = connection.execute(
            "SELECT id FROM convenio WHERE numero = ? AND modalidade = ?",
            (numero, modalidade),
        ).fetchone()
        if row:
            connection.execute(
                """
                UPDATE convenio
                SET entidade = ?, vigencia_inicio = ?, vigencia_fim = ?, notes = ?, updated_at = ?
                WHERE id = ?
                """,
                (entidade, vigencia_inicio, vigencia_fim, notes, now, row["id"]),
            )
            return int(row["id"])
        cursor = connection.execute(
            """
            INSERT INTO convenio
                (numero, modalidade, entidade, vigencia_inicio, vigencia_fim, notes, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (numero, modalidade, entidade, vigencia_inicio, vigencia_fim, notes, now, now),
        )
        return _lastrowid(cursor)


def list_convenios(db: Database) -> list[dict[str, Any]]:
    with db.connect() as connection:
        rows = connection.execute("SELECT * FROM convenio ORDER BY numero, modalidade").fetchall()
        return [dict(row) for row in rows]


def get_convenio(db: Database, convenio_id: int) -> dict[str, Any] | None:
    with db.connect() as connection:
        return _dict(connection.execute("SELECT * FROM convenio WHERE id = ?", (convenio_id,)).fetchone())


def create_payment(
    db: Database,
    convenio_id: int | None,
    parcela: str,
    data_prevista: str | None = None,
    valor_previsto: str | None = None,
    notes: str = "",
) -> int:
    now = utc_now()
    with db.transaction() as connection:
        cursor = connection.execute(
            """
            INSERT INTO payment (convenio_id, parcela, data_prevista, valor_previsto, notes, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            """,
            (convenio_id, parcela, data_prevista, valor_previsto, notes, now, now),
        )
        return _lastrowid(cursor)


def get_payment(db: Database, payment_id: int) -> dict[str, Any] | None:
    with db.connect() as connection:
        return _dict(connection.execute("SELECT * FROM payment WHERE id = ?", (payment_id,)).fetchone())


def find_or_create_payment(db: Database, convenio_id: int, parcela: str) -> int:
    now = utc_now()
    with db.transaction() as connection:
        row = connection.execute(
            "SELECT id FROM payment WHERE convenio_id = ? AND parcela = ?",
            (convenio_id, parcela),
        ).fetchone()
        if row:
            return int(row["id"])
        cursor = connection.execute(
            """
            INSERT INTO payment (convenio_id, parcela, data_prevista, valor_previsto, notes, created_at, updated_at)
            VALUES (?, ?, NULL, NULL, '', ?, ?)
            """,
            (convenio_id, parcela, now, now),
        )
        return _lastrowid(cursor)


def list_payments(db: Database, convenio_id: int | None = None) -> list[dict[str, Any]]:
    with db.connect() as connection:
        if convenio_id is None:
            rows = connection.execute("SELECT * FROM payment ORDER BY id").fetchall()
        else:
            rows = connection.execute(
                "SELECT * FROM payment WHERE convenio_id = ? ORDER BY id", (convenio_id,)
            ).fetchall()
        return [dict(row) for row in rows]


def find_block_by_hash(db: Database, sha256: str) -> dict[str, Any] | None:
    with db.connect() as connection:
        return _dict(connection.execute("SELECT * FROM block WHERE sha256 = ?", (sha256,)).fetchone())


def create_block(
    db: Database,
    sha256: str,
    original_name: str,
    original_path: str,
    page_count: int,
    status: str = "processando",
) -> int:
    now = utc_now()
    with db.transaction() as connection:
        cursor = connection.execute(
            """
            INSERT INTO block (sha256, original_name, original_path, page_count, status, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            """,
            (sha256, original_name, original_path, page_count, status, now, now),
        )
        return _lastrowid(cursor)


def update_block_status(db: Database, block_id: int, status: str) -> None:
    with db.transaction() as connection:
        connection.execute(
            "UPDATE block SET status = ?, updated_at = ? WHERE id = ?",
            (status, utc_now(), block_id),
        )


def get_block(db: Database, block_id: int) -> dict[str, Any] | None:
    with db.connect() as connection:
        return _dict(connection.execute("SELECT * FROM block WHERE id = ?", (block_id,)).fetchone())


def delete_block(db: Database, block_id: int) -> None:
    with db.transaction() as connection:
        document_ids = [
            row["id"]
            for row in connection.execute("SELECT id FROM document WHERE block_id = ?", (block_id,)).fetchall()
        ]
        for document_id in document_ids:
            connection.execute("DELETE FROM document_fts WHERE document_id = ?", (document_id,))
        connection.execute("DELETE FROM block WHERE id = ?", (block_id,))


def list_blocks(db: Database) -> list[dict[str, Any]]:
    with db.connect() as connection:
        rows = connection.execute(
            """
            SELECT b.*,
                (SELECT COUNT(*) FROM document d WHERE d.block_id = b.id) AS document_count,
                (SELECT COUNT(*) FROM document d WHERE d.block_id = b.id AND d.status IN ('proposto', 'revisar'))
                    AS review_count
            FROM block b
            ORDER BY b.created_at DESC, b.id DESC
            """
        ).fetchall()
        return [dict(row) for row in rows]


def create_pages(db: Database, block_id: int, pages: list[PageInfo]) -> dict[int, int]:
    with db.transaction() as connection:
        ids: dict[int, int] = {}
        for page in pages:
            cursor = connection.execute(
                """
                INSERT INTO page
                    (block_id, number, width_pt, height_pt, rotation, has_text_layer, text_chars,
                     image_count, is_blank, image_stddev, dark_ratio, ocr_angle, ocr_engine,
                     ocr_confidence, text)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    block_id,
                    page.number,
                    page.width_pt,
                    page.height_pt,
                    page.rotation,
                    int(page.has_text_layer),
                    page.text_chars,
                    page.image_count,
                    int(page.is_blank),
                    page.image_stddev,
                    page.dark_ratio,
                    page.ocr_angle,
                    page.ocr_engine,
                    page.ocr_confidence,
                    page.text,
                ),
            )
            ids[page.number] = _lastrowid(cursor)
        return ids


def get_pages(db: Database, block_id: int) -> list[dict[str, Any]]:
    with db.connect() as connection:
        rows = connection.execute("SELECT * FROM page WHERE block_id = ? ORDER BY number", (block_id,)).fetchall()
        return [dict(row) for row in rows]


def get_ocr_cache(db: Database, page_key: str) -> dict[str, Any] | None:
    with db.connect() as connection:
        return _dict(connection.execute("SELECT * FROM ocr_cache WHERE page_key = ?", (page_key,)).fetchone())


def put_ocr_cache(
    db: Database,
    page_key: str,
    engine: str,
    version: str,
    text: str,
    confidence: float,
    angle: int,
    is_blank: bool,
    image_stddev: float,
    dark_ratio: float,
    image_count: int,
) -> None:
    with db.transaction() as connection:
        connection.execute(
            """
            INSERT INTO ocr_cache
                (page_key, engine, version, text, confidence, angle, is_blank,
                 image_stddev, dark_ratio, image_count, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(page_key) DO UPDATE SET
                text = excluded.text,
                confidence = excluded.confidence,
                angle = excluded.angle,
                is_blank = excluded.is_blank,
                image_stddev = excluded.image_stddev,
                dark_ratio = excluded.dark_ratio,
                image_count = excluded.image_count
            """,
            (
                page_key,
                engine,
                version,
                text,
                confidence,
                angle,
                int(is_blank),
                image_stddev,
                dark_ratio,
                image_count,
                utc_now(),
            ),
        )


def create_document(
    db: Database,
    block_id: int,
    type_id: str,
    subtype: str | None = None,
    confidence: float = 0.0,
    status: str = "proposto",
    convenio_id: int | None = None,
    payment_id: int | None = None,
) -> int:
    now = utc_now()
    with db.transaction() as connection:
        cursor = connection.execute(
            """
            INSERT INTO document
                (block_id, type, subtype, confidence, status, convenio_id, payment_id, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (block_id, type_id, subtype, confidence, status, convenio_id, payment_id, now, now),
        )
        return _lastrowid(cursor)


def set_document_pages(db: Database, document_id: int, page_ids: list[int]) -> None:
    if not page_ids:
        return
    with db.transaction() as connection:
        for position, page_id in enumerate(page_ids):
            connection.execute(
                "INSERT INTO document_page (document_id, page_id, position) VALUES (?, ?, ?)",
                (document_id, page_id, position),
            )
        numbers = connection.execute(
            "SELECT number FROM page WHERE id IN ({})".format(",".join("?" for _ in page_ids)),
            page_ids,
        ).fetchall()
        if numbers:
            values = [int(row["number"]) for row in numbers]
            connection.execute(
                "UPDATE document SET page_start = ?, page_end = ?, updated_at = ? WHERE id = ?",
                (min(values), max(values), utc_now(), document_id),
            )


def list_documents(db: Database, block_id: int | None = None, status: str | None = None) -> list[dict[str, Any]]:
    clauses: list[str] = []
    params: list[Any] = []
    if block_id is not None:
        clauses.append("d.block_id = ?")
        params.append(block_id)
    if status is not None:
        clauses.append("d.status = ?")
        params.append(status)
    where = f"WHERE {' AND '.join(clauses)}" if clauses else ""
    with db.connect() as connection:
        rows = connection.execute(
            f"""
            SELECT d.*, b.original_name, c.numero AS convenio_numero
            FROM document d
            JOIN block b ON b.id = d.block_id
            LEFT JOIN convenio c ON c.id = d.convenio_id
            {where}
            ORDER BY d.block_id DESC, d.page_start, d.id
            """,
            params,
        ).fetchall()
        return [dict(row) for row in rows]


def get_document(db: Database, document_id: int) -> dict[str, Any] | None:
    with db.connect() as connection:
        return _dict(
            connection.execute(
                """
                SELECT d.*, b.original_name, c.numero AS convenio_numero
                FROM document d
                JOIN block b ON b.id = d.block_id
                LEFT JOIN convenio c ON c.id = d.convenio_id
                WHERE d.id = ?
                """,
                (document_id,),
            ).fetchone()
        )


def update_document_status(db: Database, document_id: int, status: str) -> None:
    reviewed_at = utc_now() if status == "aprovado" else None
    with db.transaction() as connection:
        connection.execute(
            "UPDATE document SET status = ?, reviewed_at = ?, updated_at = ? WHERE id = ?",
            (status, reviewed_at, utc_now(), document_id),
        )


def assign_document(db: Database, document_id: int, convenio_id: int | None, payment_id: int | None) -> None:
    with db.transaction() as connection:
        connection.execute(
            "UPDATE document SET convenio_id = ?, payment_id = ?, updated_at = ? WHERE id = ?",
            (convenio_id, payment_id, utc_now(), document_id),
        )


def add_field(db: Database, document_id: int, page_id: int | None, field: ExtractedField) -> None:
    bbox = json.dumps(field.bbox) if field.bbox else None
    with db.transaction() as connection:
        connection.execute(
            """
            INSERT INTO field
                (document_id, name, raw_value, norm_value, value_type, page_id, bbox, confidence, extractor)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(document_id, name) DO UPDATE SET
                raw_value = excluded.raw_value,
                norm_value = excluded.norm_value,
                value_type = excluded.value_type,
                page_id = excluded.page_id,
                bbox = excluded.bbox,
                confidence = excluded.confidence,
                extractor = excluded.extractor
            """,
            (
                document_id,
                field.name,
                field.raw_value,
                field.norm_value,
                field.value_type,
                page_id,
                bbox,
                field.confidence,
                field.extractor,
            ),
        )


def get_document_page_numbers(db: Database, document_id: int) -> list[int]:
    with db.connect() as connection:
        rows = connection.execute(
            """
            SELECT p.number
            FROM document_page dp
            JOIN page p ON p.id = dp.page_id
            WHERE dp.document_id = ?
            ORDER BY dp.position
            """,
            (document_id,),
        ).fetchall()
        return [int(row["number"]) for row in rows]


def set_document_export_path(db: Database, document_id: int, path: str) -> None:
    with db.transaction() as connection:
        connection.execute(
            "UPDATE document SET export_path = ?, updated_at = ? WHERE id = ?",
            (path, utc_now(), document_id),
        )


def list_fields(db: Database, document_id: int) -> list[dict[str, Any]]:
    with db.connect() as connection:
        rows = connection.execute("SELECT * FROM field WHERE document_id = ? ORDER BY name", (document_id,)).fetchall()
        return [dict(row) for row in rows]


def add_identifier(db: Database, document_id: int, identifier: IdentifierValue) -> None:
    with db.transaction() as connection:
        connection.execute(
            """
            INSERT OR IGNORE INTO identifier
                (document_id, scheme, raw_value, norm_value, confidence)
            VALUES (?, ?, ?, ?, ?)
            """,
            (
                document_id,
                identifier.scheme,
                identifier.raw_value,
                identifier.norm_value,
                identifier.confidence,
            ),
        )


def list_identifiers(db: Database, document_id: int) -> list[dict[str, Any]]:
    with db.connect() as connection:
        rows = connection.execute(
            "SELECT * FROM identifier WHERE document_id = ? ORDER BY scheme", (document_id,)
        ).fetchall()
        return [dict(row) for row in rows]


def add_link(db: Database, source_document_id: int, target_document_id: int, link: LinkProposal) -> None:
    with db.transaction() as connection:
        connection.execute(
            """
            INSERT INTO link
                (source_document_id, target_document_id, relation, confidence, evidence, status, created_at)
            VALUES (?, ?, ?, ?, ?, 'proposto', ?)
            ON CONFLICT(source_document_id, target_document_id, relation) DO UPDATE SET
                confidence = excluded.confidence,
                evidence = excluded.evidence
            """,
            (
                source_document_id,
                target_document_id,
                link.relation,
                link.confidence,
                link.evidence,
                utc_now(),
            ),
        )


def list_links(db: Database, document_id: int | None = None) -> list[dict[str, Any]]:
    with db.connect() as connection:
        if document_id is None:
            rows = connection.execute("SELECT * FROM link ORDER BY id").fetchall()
        else:
            rows = connection.execute(
                "SELECT * FROM link WHERE source_document_id = ? OR target_document_id = ? ORDER BY id",
                (document_id, document_id),
            ).fetchall()
        return [dict(row) for row in rows]


def update_link_status(db: Database, link_id: int, status: str) -> None:
    with db.transaction() as connection:
        connection.execute("UPDATE link SET status = ? WHERE id = ?", (status, link_id))


def clear_validations(db: Database, document_id: int) -> None:
    with db.transaction() as connection:
        connection.execute("DELETE FROM validation WHERE document_id = ?", (document_id,))


def add_validation(db: Database, document_id: int, validation: ValidationResult) -> None:
    with db.transaction() as connection:
        connection.execute(
            """
            INSERT INTO validation (document_id, rule, severity, passed, message, created_at)
            VALUES (?, ?, ?, ?, ?, ?)
            """,
            (
                document_id,
                validation.rule,
                validation.severity,
                int(validation.passed),
                validation.message,
                utc_now(),
            ),
        )


def list_validations(db: Database, document_id: int) -> list[dict[str, Any]]:
    with db.connect() as connection:
        rows = connection.execute(
            "SELECT * FROM validation WHERE document_id = ? ORDER BY id", (document_id,)
        ).fetchall()
        return [dict(row) for row in rows]


def index_document(db: Database, document_id: int, text: str) -> None:
    with db.transaction() as connection:
        connection.execute("DELETE FROM document_fts WHERE document_id = ?", (document_id,))
        connection.execute("INSERT INTO document_fts (document_id, text) VALUES (?, ?)", (document_id, text))


def search_documents(db: Database, query: str, limit: int = 50) -> list[dict[str, Any]]:
    terms = [term for term in re.split(r"\s+", query.strip()) if term]
    if not terms:
        return []
    fts_query = " AND ".join(f'"{term.replace(chr(34), " ")}"' for term in terms)
    with db.connect() as connection:
        try:
            rows = connection.execute(
                """
                SELECT d.*, b.original_name, c.numero AS convenio_numero,
                       snippet(document_fts, 1, '[', ']', '...', 20) AS snippet
                FROM document_fts
                JOIN document d ON d.id = document_fts.document_id
                JOIN block b ON b.id = d.block_id
                LEFT JOIN convenio c ON c.id = d.convenio_id
                WHERE document_fts MATCH ?
                ORDER BY rank
                LIMIT ?
                """,
                (fts_query, limit),
            ).fetchall()
        except sqlite3.OperationalError:
            return []
        return [dict(row) for row in rows]


def add_audit(
    db: Database,
    entity: str,
    entity_id: int,
    action: str,
    before: dict[str, Any] | None = None,
    after: dict[str, Any] | None = None,
) -> None:
    with db.transaction() as connection:
        connection.execute(
            """
            INSERT INTO audit (entity, entity_id, action, before, after, created_at)
            VALUES (?, ?, ?, ?, ?, ?)
            """,
            (
                entity,
                entity_id,
                action,
                json.dumps(before, ensure_ascii=False) if before else None,
                json.dumps(after, ensure_ascii=False) if after else None,
                utc_now(),
            ),
        )


def get_stats(db: Database) -> dict[str, int]:
    with db.connect() as connection:
        row = connection.execute(
            """
            SELECT
                (SELECT COUNT(*) FROM block) AS blocks,
                (SELECT COUNT(*) FROM document) AS documents,
                (SELECT COUNT(*) FROM document WHERE status IN ('proposto', 'revisar')) AS review,
                (SELECT COUNT(*) FROM convenio) AS convenios
            """
        ).fetchone()
        return {key: int(value) for key, value in dict(row).items()}


def document_text(db: Database, document_id: int) -> str:
    with db.connect() as connection:
        rows = connection.execute(
            """
            SELECT p.text
            FROM document_page dp
            JOIN page p ON p.id = dp.page_id
            WHERE dp.document_id = ?
            ORDER BY dp.position
            """,
            (document_id,),
        ).fetchall()
        return "\n\n".join(row["text"] for row in rows)


def save_document_proposal(
    db: Database,
    block_id: int,
    proposal: DocumentProposal,
    page_id_map: dict[int, int],
    convenio_id: int | None = None,
    payment_id: int | None = None,
) -> int:
    document_id = create_document(
        db,
        block_id=block_id,
        type_id=proposal.type_id,
        subtype=proposal.subtype,
        confidence=proposal.confidence,
        status=proposal.status,
        convenio_id=convenio_id,
        payment_id=payment_id,
    )
    page_ids = [page_id_map[number] for number in proposal.page_numbers if number in page_id_map]
    set_document_pages(db, document_id, page_ids)
    for field in proposal.fields:
        page_id = page_id_map.get(field.page_number) if field.page_number else None
        add_field(db, document_id, page_id, field)
    for identifier in proposal.identifiers:
        add_identifier(db, document_id, identifier)
    for validation in proposal.validations:
        add_validation(db, document_id, validation)
    index_document(db, document_id, document_text(db, document_id))
    return document_id
