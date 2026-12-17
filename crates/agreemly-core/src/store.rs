//! SQLite store for the Rust rewrite.
//!
//! Schema v1 covers convenios (with their physical folder path),
//! payments, scanned documents and their fields/provenance, plus an
//! audit trail. Additive block-ingestion tables (`block`, `page`,
//! `document_page`, `link`) sit beside them for the payment-block
//! pipeline port; block originals keep no file name or path in the
//! database (only their SHA-256 and page count).

use std::path::Path;

use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, params};

use crate::FieldInput;
use crate::Result;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS convenio (
    id INTEGER PRIMARY KEY,
    numero TEXT NOT NULL,
    modalidade TEXT NOT NULL DEFAULT 'outro',
    entidade TEXT NOT NULL DEFAULT '',
    folder_name TEXT NOT NULL DEFAULT '',
    folder_path TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (numero, modalidade)
);
CREATE TABLE IF NOT EXISTS payment (
    id INTEGER PRIMARY KEY,
    convenio_id INTEGER NOT NULL REFERENCES convenio(id) ON DELETE CASCADE,
    parcela TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (convenio_id, parcela)
);
CREATE TABLE IF NOT EXISTS document (
    id INTEGER PRIMARY KEY,
    convenio_id INTEGER NOT NULL REFERENCES convenio(id) ON DELETE CASCADE,
    payment_id INTEGER REFERENCES payment(id) ON DELETE SET NULL,
    doc_type TEXT NOT NULL,
    status TEXT NOT NULL,
    file_path TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS field (
    id INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    source TEXT NOT NULL,
    confidence REAL NOT NULL DEFAULT 1.0,
    UNIQUE (document_id, name)
);
CREATE TABLE IF NOT EXISTS audit (
    id INTEGER PRIMARY KEY,
    entity TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    action TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS block (
    id INTEGER PRIMARY KEY,
    sha256 TEXT NOT NULL UNIQUE,
    page_count INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'novo',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS page (
    id INTEGER PRIMARY KEY,
    block_id INTEGER NOT NULL REFERENCES block(id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    doc_type TEXT NOT NULL DEFAULT 'outro',
    confidence REAL NOT NULL DEFAULT 0,
    has_text_layer INTEGER NOT NULL DEFAULT 0,
    text_chars INTEGER NOT NULL DEFAULT 0,
    image_count INTEGER NOT NULL DEFAULT 0,
    is_blank INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT '',
    text TEXT NOT NULL DEFAULT '',
    UNIQUE (block_id, number)
);
CREATE TABLE IF NOT EXISTS document_page (
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    block_page_id INTEGER NOT NULL REFERENCES page(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (document_id, block_page_id),
    UNIQUE (block_page_id),
    UNIQUE (document_id, position)
);
CREATE TABLE IF NOT EXISTS link (
    id INTEGER PRIMARY KEY,
    source_document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    target_document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    relation TEXT NOT NULL,
    confidence REAL NOT NULL DEFAULT 0,
    evidence TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE (source_document_id, target_document_id, relation)
);
";

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// A registered convenio and its physical folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Convenio {
    pub id: i64,
    pub numero: String,
    pub modalidade: String,
    pub entidade: String,
    pub folder_name: String,
    pub folder_path: String,
}

/// A cataloged document with its confirmed fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub id: i64,
    pub convenio_id: i64,
    pub doc_type: String,
    pub status: String,
    pub file_path: String,
    pub fields: Vec<FieldInput>,
}

/// One ingested payment block (identified by content hash only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: i64,
    pub sha256: String,
    pub page_count: usize,
    pub status: String,
}

/// One recognized block page as persisted for reuse/review.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredPage {
    pub id: i64,
    pub number: usize,
    /// Classified document type id for this page.
    pub doc_type: String,
    pub confidence: f64,
    pub has_text_layer: bool,
    pub text_chars: usize,
    pub image_count: usize,
    pub is_blank: bool,
    /// Engine that produced `text` (`text-layer`, `ppocr`, ...).
    pub source: String,
    pub text: String,
}

/// One persisted deterministic link between two cataloged documents.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub id: i64,
    pub source_document_id: i64,
    pub target_document_id: i64,
    pub relation: String,
    pub confidence: f64,
    pub evidence: String,
}

/// Opens SQLite connections for one database file.
#[derive(Debug, Clone)]
pub struct Store {
    path: std::path::PathBuf,
}

impl Store {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }

    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(&self.path)?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(connection)
    }

    /// Creates tables if needed. Idempotent.
    pub fn initialize(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let connection = self.connect()?;
        connection.execute_batch(SCHEMA)?;
        Ok(())
    }

    /// Inserts or updates a convenio by `(numero, modalidade)`.
    pub fn upsert_convenio(
        &self,
        numero: &str,
        modalidade: &str,
        entidade: &str,
        folder_name: &str,
        folder_path: &str,
    ) -> Result<i64> {
        let connection = self.connect()?;
        let existing: Option<i64> = connection
            .query_row(
                "SELECT id FROM convenio WHERE numero = ?1 AND modalidade = ?2",
                params![numero, modalidade],
                |row| row.get(0),
            )
            .optional()?;
        let stamp = now();
        if let Some(id) = existing {
            connection.execute(
                "UPDATE convenio SET entidade = ?1, folder_name = ?2, folder_path = ?3, updated_at = ?4 WHERE id = ?5",
                params![entidade, folder_name, folder_path, stamp, id],
            )?;
            return Ok(id);
        }
        connection.execute(
            "INSERT INTO convenio (numero, modalidade, entidade, folder_name, folder_path, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![numero, modalidade, entidade, folder_name, folder_path, stamp],
        )?;
        Ok(connection.last_insert_rowid())
    }

    pub fn list_convenios(&self) -> Result<Vec<Convenio>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT id, numero, modalidade, entidade, folder_name, folder_path FROM convenio ORDER BY numero, modalidade",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Convenio {
                id: row.get(0)?,
                numero: row.get(1)?,
                modalidade: row.get(2)?,
                entidade: row.get(3)?,
                folder_name: row.get(4)?,
                folder_path: row.get(5)?,
            })
        })?;
        let mut convenios = Vec::new();
        for row in rows {
            convenios.push(row?);
        }
        Ok(convenios)
    }

    pub fn get_convenio(&self, id: i64) -> Result<Option<Convenio>> {
        let connection = self.connect()?;
        let result = connection.query_row(
            "SELECT id, numero, modalidade, entidade, folder_name, folder_path FROM convenio WHERE id = ?1",
            params![id],
            |row| {
                Ok(Convenio {
                    id: row.get(0)?,
                    numero: row.get(1)?,
                    modalidade: row.get(2)?,
                    entidade: row.get(3)?,
                    folder_name: row.get(4)?,
                    folder_path: row.get(5)?,
                })
            },
        );
        Ok(result.optional()?)
    }

    /// Finds a convenio by its numero (first match when modalidades repeat).
    pub fn find_convenio_by_numero(&self, numero: &str) -> Result<Option<Convenio>> {
        let connection = self.connect()?;
        let result = connection.query_row(
            "SELECT id, numero, modalidade, entidade, folder_name, folder_path FROM convenio WHERE numero = ?1 ORDER BY id LIMIT 1",
            params![numero],
            |row| {
                Ok(Convenio {
                    id: row.get(0)?,
                    numero: row.get(1)?,
                    modalidade: row.get(2)?,
                    entidade: row.get(3)?,
                    folder_name: row.get(4)?,
                    folder_path: row.get(5)?,
                })
            },
        );
        Ok(result.optional()?)
    }

    pub fn find_or_create_payment(&self, convenio_id: i64, parcela: &str) -> Result<i64> {
        let connection = self.connect()?;
        let existing: Option<i64> = connection
            .query_row(
                "SELECT id FROM payment WHERE convenio_id = ?1 AND parcela = ?2",
                params![convenio_id, parcela],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            return Ok(id);
        }
        connection.execute(
            "INSERT INTO payment (convenio_id, parcela, created_at) VALUES (?1, ?2, ?3)",
            params![convenio_id, parcela, now()],
        )?;
        Ok(connection.last_insert_rowid())
    }

    /// Stores a document and its fields atomically, plus an audit entry.
    pub fn insert_document(
        &self,
        convenio_id: i64,
        payment_id: Option<i64>,
        doc_type: &str,
        status: &str,
        file_path: &str,
        fields: &[FieldInput],
    ) -> Result<i64> {
        let mut connection = self.connect()?;
        let stamp = now();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO document (convenio_id, payment_id, doc_type, status, file_path, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![convenio_id, payment_id, doc_type, status, file_path, stamp],
        )?;
        let document_id = transaction.last_insert_rowid();
        for field in fields {
            transaction.execute(
                "INSERT OR REPLACE INTO field (document_id, name, value, source, confidence) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![document_id, field.name, field.value, field.source, field.confidence],
            )?;
        }
        transaction.execute(
            "INSERT INTO audit (entity, entity_id, action, detail, created_at) VALUES ('document', ?1, 'saved', ?2, ?3)",
            params![document_id, file_path, stamp],
        )?;
        transaction.commit()?;
        Ok(document_id)
    }

    pub fn get_document(&self, id: i64) -> Result<Option<Document>> {
        let connection = self.connect()?;
        let head = connection
            .query_row(
                "SELECT id, convenio_id, doc_type, status, file_path FROM document WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, convenio_id, doc_type, status, file_path)) = head else {
            return Ok(None);
        };
        let mut statement = connection.prepare(
            "SELECT name, value, source, confidence FROM field WHERE document_id = ?1 ORDER BY name",
        )?;
        let rows = statement.query_map(params![id], |row| {
            Ok(FieldInput {
                name: row.get(0)?,
                value: row.get(1)?,
                source: row.get(2)?,
                confidence: row.get(3)?,
            })
        })?;
        let mut fields = Vec::new();
        for row in rows {
            fields.push(row?);
        }
        Ok(Some(Document {
            id,
            convenio_id,
            doc_type,
            status,
            file_path,
            fields,
        }))
    }

    /// Finds a block by its content hash.
    pub fn find_block_by_hash(&self, sha256: &str) -> Result<Option<Block>> {
        let connection = self.connect()?;
        let result = connection.query_row(
            "SELECT id, sha256, page_count, status FROM block WHERE sha256 = ?1",
            params![sha256],
            |row| {
                Ok(Block {
                    id: row.get(0)?,
                    sha256: row.get(1)?,
                    page_count: row.get(2)?,
                    status: row.get(3)?,
                })
            },
        );
        Ok(result.optional()?)
    }

    /// Registers a new block (fails on duplicate hash; callers check first).
    pub fn create_block(&self, sha256: &str, page_count: usize, status: &str) -> Result<i64> {
        let connection = self.connect()?;
        let stamp = now();
        connection.execute(
            "INSERT INTO block (sha256, page_count, status, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![sha256, page_count, status, stamp],
        )?;
        Ok(connection.last_insert_rowid())
    }

    pub fn update_block_status(&self, block_id: i64, status: &str) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "UPDATE block SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status, now(), block_id],
        )?;
        Ok(())
    }

    /// Deletes a block and its pages (used to restart a partial prepare).
    pub fn delete_block(&self, block_id: i64) -> Result<()> {
        let connection = self.connect()?;
        connection.execute("DELETE FROM block WHERE id = ?1", params![block_id])?;
        Ok(())
    }

    pub fn list_blocks(&self) -> Result<Vec<Block>> {
        let connection = self.connect()?;
        let mut statement =
            connection.prepare("SELECT id, sha256, page_count, status FROM block ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            Ok(Block {
                id: row.get(0)?,
                sha256: row.get(1)?,
                page_count: row.get(2)?,
                status: row.get(3)?,
            })
        })?;
        let mut blocks = Vec::new();
        for row in rows {
            blocks.push(row?);
        }
        Ok(blocks)
    }

    /// Stores the recognized pages of a block atomically; returns their
    /// row ids in input order.
    pub fn create_pages(&self, block_id: i64, pages: &[StoredPage]) -> Result<Vec<i64>> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        let mut ids = Vec::with_capacity(pages.len());
        for page in pages {
            transaction.execute(
                "INSERT INTO page (block_id, number, doc_type, confidence, has_text_layer, \
                 text_chars, image_count, is_blank, source, text) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    block_id,
                    page.number,
                    page.doc_type,
                    page.confidence,
                    page.has_text_layer,
                    page.text_chars,
                    page.image_count,
                    page.is_blank,
                    page.source,
                    page.text,
                ],
            )?;
            ids.push(transaction.last_insert_rowid());
        }
        transaction.commit()?;
        Ok(ids)
    }

    pub fn list_pages(&self, block_id: i64) -> Result<Vec<StoredPage>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT id, number, doc_type, confidence, has_text_layer, text_chars, \
             image_count, is_blank, source, text FROM page WHERE block_id = ?1 ORDER BY number",
        )?;
        let rows = statement.query_map(params![block_id], |row| {
            Ok(StoredPage {
                id: row.get(0)?,
                number: row.get(1)?,
                doc_type: row.get(2)?,
                confidence: row.get(3)?,
                has_text_layer: row.get(4)?,
                text_chars: row.get(5)?,
                image_count: row.get(6)?,
                is_blank: row.get(7)?,
                source: row.get(8)?,
                text: row.get(9)?,
            })
        })?;
        let mut pages = Vec::new();
        for row in rows {
            pages.push(row?);
        }
        Ok(pages)
    }

    /// Persists one deterministic link (ignored when already present).
    pub fn add_link(
        &self,
        source_document_id: i64,
        target_document_id: i64,
        relation: &str,
        confidence: f64,
        evidence: &str,
    ) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "INSERT OR IGNORE INTO link (source_document_id, target_document_id, relation, \
             confidence, evidence, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                source_document_id,
                target_document_id,
                relation,
                confidence,
                evidence,
                now(),
            ],
        )?;
        Ok(())
    }

    pub fn list_links(&self) -> Result<Vec<Link>> {
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "SELECT id, source_document_id, target_document_id, relation, confidence, evidence \
             FROM link ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Link {
                id: row.get(0)?,
                source_document_id: row.get(1)?,
                target_document_id: row.get(2)?,
                relation: row.get(3)?,
                confidence: row.get(4)?,
                evidence: row.get(5)?,
            })
        })?;
        let mut links = Vec::new();
        for row in rows {
            links.push(row?);
        }
        Ok(links)
    }

    pub fn add_audit(
        &self,
        entity: &str,
        entity_id: i64,
        action: &str,
        detail: &str,
    ) -> Result<()> {
        let connection = self.connect()?;
        connection.execute(
            "INSERT INTO audit (entity, entity_id, action, detail, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![entity, entity_id, action, detail, now()],
        )?;
        Ok(())
    }
}

trait Optional<T> {
    fn optional(self) -> rusqlite::Result<Option<T>>;
}

impl<T> Optional<T> for rusqlite::Result<T> {
    fn optional(self) -> rusqlite::Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convenio_and_document_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::new(&dir.path().join("test.db"));
        store.initialize().expect("init");
        let convenio_id = store
            .upsert_convenio(
                "0001/2099",
                "outro",
                "",
                "0001-2099",
                "/tmp/convenios/0001-2099",
            )
            .expect("upsert");
        let fields = vec![FieldInput::user("numero", "0007-1-2099")];
        let document_id = store
            .insert_document(
                convenio_id,
                None,
                "nota_empenho",
                "aprovado",
                "/tmp/x.pdf",
                &fields,
            )
            .expect("insert");
        let document = store
            .get_document(document_id)
            .expect("get")
            .expect("document");
        assert_eq!(document.doc_type, "nota_empenho");
        assert_eq!(document.fields.len(), 1);
        assert_eq!(document.fields[0].value, "0007-1-2099");
        assert_eq!(
            store
                .find_convenio_by_numero("0001/2099")
                .expect("find")
                .expect("convenio")
                .id,
            convenio_id
        );
    }
}
