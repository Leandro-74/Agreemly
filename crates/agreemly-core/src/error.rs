//! Error types for the Agreemly core engine.

/// Errors returned by core operations.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("unknown document type: {0}")]
    UnknownDocumentType(String),
    #[error("convenio not found: {0}")]
    ConvenioNotFound(String),
    #[error("scanner settings are invalid: {0}")]
    InvalidScannerSettings(String),
    #[error("scanner error: {0}")]
    Scanner(String),
    #[error("the scanner returned no pages")]
    EmptyScan,
    #[error("unsupported scanned page format: {0}")]
    UnsupportedPageFormat(String),
    #[error("failed to assemble the scanned PDF: {0}")]
    PdfAssembly(String),
    #[error("pdf text extraction failed: {0}")]
    PdfText(String),
    #[error("ocr error: {0}")]
    Ocr(String),
    #[error("invalid field {name}: {reason}")]
    InvalidField { name: String, reason: String },
}

/// Result alias used across the core crate.
pub type Result<T> = std::result::Result<T, CoreError>;
