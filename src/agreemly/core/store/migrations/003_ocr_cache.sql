CREATE TABLE IF NOT EXISTS ocr_cache (
    page_key TEXT PRIMARY KEY,
    engine TEXT NOT NULL,
    version TEXT NOT NULL,
    text TEXT NOT NULL,
    confidence REAL NOT NULL,
    angle INTEGER NOT NULL,
    is_blank INTEGER NOT NULL,
    image_stddev REAL NOT NULL,
    dark_ratio REAL NOT NULL,
    image_count INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
