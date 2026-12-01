"""SQLite connection and migration runner."""

from __future__ import annotations

import importlib.resources
import sqlite3
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path


class Database:
    def __init__(self, path: Path) -> None:
        self.path = Path(path)

    def connect(self) -> sqlite3.Connection:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        connection = sqlite3.connect(self.path, timeout=30)
        connection.row_factory = sqlite3.Row
        connection.execute("PRAGMA foreign_keys = ON")
        connection.execute("PRAGMA journal_mode = WAL")
        connection.execute("PRAGMA synchronous = NORMAL")
        return connection

    @contextmanager
    def transaction(self) -> Iterator[sqlite3.Connection]:
        connection = self.connect()
        try:
            yield connection
            connection.commit()
        except Exception:
            connection.rollback()
            raise
        finally:
            connection.close()

    def initialize(self) -> None:
        with self.connect() as connection:
            version = int(connection.execute("PRAGMA user_version").fetchone()[0])
            package = importlib.resources.files("agreemly.core.store.migrations")
            migrations = sorted(
                (item for item in package.iterdir() if item.name.endswith(".sql")),
                key=lambda item: int(item.name.split("_", 1)[0]),
            )
            for migration in migrations:
                number = int(migration.name.split("_", 1)[0])
                if number <= version:
                    continue
                sql = migration.read_text(encoding="utf-8")
                connection.executescript(sql)
                connection.execute(f"PRAGMA user_version = {number}")
                connection.commit()

    def has_fts5(self) -> bool:
        with self.connect() as connection:
            try:
                connection.execute("CREATE VIRTUAL TABLE IF NOT EXISTS _fts_probe USING fts5(x)")
                connection.execute("DROP TABLE IF EXISTS _fts_probe")
                return True
            except sqlite3.OperationalError:
                return False
