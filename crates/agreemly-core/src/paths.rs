//! Workspace locations and scanner configuration.
//!
//! The physical convenio trees live outside the workspace, under a
//! `Convênios` folder in the user's Documents directory by default. The
//! workspace (database, scan cache, logs) mirrors the Python application:
//! `Documents/Agreemly` unless overridden.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{CoreError, Result};

/// On-disk locations for the application.
#[derive(Debug, Clone)]
pub struct Paths {
    pub workspace: PathBuf,
    pub convenios_root: PathBuf,
}

impl Paths {
    /// Discovers locations from the environment and the platform defaults.
    pub fn discover() -> Result<Self> {
        let documents = documents_dir()?;
        Ok(Self {
            workspace: env::var_os("AGREEMLY_WORKSPACE")
                .map_or_else(|| documents.join("Agreemly"), PathBuf::from),
            convenios_root: env::var_os("AGREEMLY_CONVENIOS_DIR")
                .map_or_else(|| documents.join("Convênios"), PathBuf::from),
        })
    }

    /// Explicit locations (used by tests and by embedders).
    pub fn with_roots(workspace: PathBuf, convenios_root: PathBuf) -> Self {
        Self {
            workspace,
            convenios_root,
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.workspace.join("agreemly.db")
    }

    pub fn config_path(&self) -> PathBuf {
        self.workspace.join("config.toml")
    }

    pub fn scans_dir(&self) -> PathBuf {
        self.workspace.join("cache").join("scans")
    }

    /// Cache of original block PDFs, named by content hash.
    pub fn originals_dir(&self) -> PathBuf {
        self.workspace.join("cache").join("originals")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.workspace.join("logs")
    }

    /// Creates the workspace directories. The convenios root is created
    /// lazily when the first convenio is made.
    pub fn ensure_workspace_dirs(&self) -> Result<()> {
        for dir in [
            &self.workspace,
            &self.scans_dir(),
            &self.originals_dir(),
            &self.logs_dir(),
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// Loads `[ocr]` settings; used only when the `ocr` feature and a
    /// configured `model_dir` together enable the PP-OCR engine.
    pub fn load_ocr_config(&self) -> OcrConfig {
        let mut config = OcrConfig::default();
        if let Ok(text) = fs::read_to_string(self.config_path())
            && let Ok(parsed) = toml::from_str::<FileConfig>(&text)
            && let Some(ocr) = parsed.ocr
        {
            config = ocr;
        }
        config.apply_env_overrides();
        config
    }

    pub fn load_scanner_config(&self) -> ScannerConfig {
        let mut config = ScannerConfig::default();
        if let Ok(text) = fs::read_to_string(self.config_path())
            && let Ok(parsed) = toml::from_str::<FileConfig>(&text)
            && let Some(scanner) = parsed.scanner
        {
            config = scanner;
        }
        config.apply_env_overrides();
        config
    }
}

fn documents_dir() -> Result<PathBuf> {
    directories::UserDirs::new()
        .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
        .ok_or_else(|| {
            CoreError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "user documents directory not found",
            ))
        })
}

/// Scanner settings persisted in `config.toml` under `[scanner]` and
/// overridable by environment variables.
#[derive(Debug, Clone, Deserialize)]
pub struct ScannerConfig {
    /// eSCL device base URL, for example `http://192.0.2.50`.
    #[serde(default)]
    pub device_url: Option<String>,
    /// `auto`, `platen`, `adf` or `adf-duplex`.
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default = "default_dpi")]
    pub dpi: u32,
    /// `color`, `grayscale` or `black-and-white`.
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_page_size")]
    pub page_size: String,
}

impl Default for ScannerConfig {
    fn default() -> Self {
        Self {
            device_url: None,
            source: default_source(),
            dpi: default_dpi(),
            color: default_color(),
            page_size: default_page_size(),
        }
    }
}

impl ScannerConfig {
    fn apply_env_overrides(&mut self) {
        if let Ok(value) = env::var("AGREEMLY_SCANNER_URL") {
            self.device_url = Some(value);
        }
        if let Ok(value) = env::var("AGREEMLY_SCANNER_SOURCE") {
            self.source = value;
        }
        if let Ok(value) = env::var("AGREEMLY_SCANNER_DPI")
            && let Ok(dpi) = value.parse()
        {
            self.dpi = dpi;
        }
    }
}

/// OCR settings persisted in `config.toml` under `[ocr]` and
/// overridable by environment variables. Models are local files only;
/// they are never downloaded at runtime.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OcrConfig {
    /// Directory holding the PP-OCR model files (`pp-ocrv6_small_det.onnx`,
    /// `pp-ocrv6_small_rec.onnx`, `ppocrv6_dict.txt`). Unset disables the
    /// scanned-page OCR engine.
    #[serde(default)]
    pub model_dir: Option<PathBuf>,
}

impl OcrConfig {
    fn apply_env_overrides(&mut self) {
        if let Ok(value) = env::var("AGREEMLY_OCR_MODEL_DIR") {
            self.model_dir = Some(PathBuf::from(value));
        }
    }
}

#[derive(Debug, Deserialize)]
struct FileConfig {
    scanner: Option<ScannerConfig>,
    ocr: Option<OcrConfig>,
}

fn default_source() -> String {
    "auto".to_owned()
}

fn default_dpi() -> u32 {
    300
}

fn default_color() -> String {
    "color".to_owned()
}

fn default_page_size() -> String {
    "a4".to_owned()
}

/// Returns the user's documents directory (configurable in tests via env).
pub fn user_documents_dir() -> Result<PathBuf> {
    documents_dir()
}
