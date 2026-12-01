PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS workspace_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS convenio (
    id INTEGER PRIMARY KEY,
    numero TEXT NOT NULL,
    modalidade TEXT NOT NULL DEFAULT 'outro',
    entidade TEXT NOT NULL DEFAULT '',
    vigencia_inicio TEXT,
    vigencia_fim TEXT,
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (numero, modalidade)
);

CREATE TABLE IF NOT EXISTS payment (
    id INTEGER PRIMARY KEY,
    convenio_id INTEGER REFERENCES convenio(id) ON DELETE SET NULL,
    parcela TEXT NOT NULL DEFAULT '',
    data_prevista TEXT,
    valor_previsto TEXT,
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS block (
    id INTEGER PRIMARY KEY,
    sha256 TEXT NOT NULL UNIQUE,
    original_name TEXT NOT NULL,
    original_path TEXT NOT NULL,
    page_count INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'novo',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS page (
    id INTEGER PRIMARY KEY,
    block_id INTEGER NOT NULL REFERENCES block(id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    width_pt REAL,
    height_pt REAL,
    rotation INTEGER NOT NULL DEFAULT 0,
    has_text_layer INTEGER NOT NULL DEFAULT 0,
    text_chars INTEGER NOT NULL DEFAULT 0,
    image_count INTEGER NOT NULL DEFAULT 0,
    is_blank INTEGER NOT NULL DEFAULT 0,
    image_stddev REAL NOT NULL DEFAULT 0,
    dark_ratio REAL NOT NULL DEFAULT 0,
    ocr_angle INTEGER,
    ocr_engine TEXT,
    ocr_confidence REAL,
    text TEXT NOT NULL DEFAULT '',
    UNIQUE (block_id, number)
);

CREATE TABLE IF NOT EXISTS document (
    id INTEGER PRIMARY KEY,
    block_id INTEGER NOT NULL REFERENCES block(id) ON DELETE CASCADE,
    type TEXT NOT NULL,
    subtype TEXT,
    confidence REAL NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'proposto',
    convenio_id INTEGER REFERENCES convenio(id) ON DELETE SET NULL,
    payment_id INTEGER REFERENCES payment(id) ON DELETE SET NULL,
    page_start INTEGER,
    page_end INTEGER,
    reviewed_at TEXT,
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS document_page (
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    page_id INTEGER NOT NULL REFERENCES page(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (document_id, page_id),
    UNIQUE (page_id),
    UNIQUE (document_id, position)
);

CREATE TABLE IF NOT EXISTS field (
    id INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    raw_value TEXT NOT NULL DEFAULT '',
    norm_value TEXT NOT NULL DEFAULT '',
    value_type TEXT NOT NULL DEFAULT 'text',
    page_id INTEGER REFERENCES page(id) ON DELETE SET NULL,
    bbox TEXT,
    confidence REAL NOT NULL DEFAULT 0,
    extractor TEXT NOT NULL DEFAULT '',
    reviewed INTEGER NOT NULL DEFAULT 0,
    UNIQUE (document_id, name)
);

CREATE TABLE IF NOT EXISTS identifier (
    id INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    scheme TEXT NOT NULL,
    raw_value TEXT NOT NULL,
    norm_value TEXT NOT NULL,
    confidence REAL NOT NULL DEFAULT 0,
    UNIQUE (document_id, scheme, norm_value)
);

CREATE TABLE IF NOT EXISTS link (
    id INTEGER PRIMARY KEY,
    source_document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    target_document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    relation TEXT NOT NULL,
    confidence REAL NOT NULL DEFAULT 0,
    evidence TEXT NOT NULL DEFAULT '{}',
    status TEXT NOT NULL DEFAULT 'proposto',
    created_at TEXT NOT NULL,
    UNIQUE (source_document_id, target_document_id, relation)
);

CREATE TABLE IF NOT EXISTS validation (
    id INTEGER PRIMARY KEY,
    document_id INTEGER NOT NULL REFERENCES document(id) ON DELETE CASCADE,
    rule TEXT NOT NULL,
    severity TEXT NOT NULL DEFAULT 'aviso',
    passed INTEGER NOT NULL DEFAULT 1,
    message TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit (
    id INTEGER PRIMARY KEY,
    entity TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    action TEXT NOT NULL,
    before TEXT,
    after TEXT,
    created_at TEXT NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS document_fts USING fts5(
    document_id UNINDEXED,
    text,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE INDEX IF NOT EXISTS idx_page_block ON page(block_id, number);
CREATE INDEX IF NOT EXISTS idx_document_block ON document(block_id, status);
CREATE INDEX IF NOT EXISTS idx_document_type ON document(type);
CREATE INDEX IF NOT EXISTS idx_field_document ON field(document_id);
CREATE INDEX IF NOT EXISTS idx_identifier_document ON identifier(document_id);
CREATE INDEX IF NOT EXISTS idx_identifier_norm ON identifier(norm_value);
CREATE INDEX IF NOT EXISTS idx_link_source ON link(source_document_id);
CREATE INDEX IF NOT EXISTS idx_link_target ON link(target_document_id);
CREATE INDEX IF NOT EXISTS idx_validation_document ON validation(document_id);
