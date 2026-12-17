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
        Self::resolve(None, None)
    }

    /// Resolves each root independently: explicit override (CLI flag)
    /// wins, then the environment variable, then the platform
    /// Documents default (absolutized). The Documents directory is
    /// only consulted for roots that still need a default, so mixed
    /// flag/env combinations work even where no Documents directory
    /// can be resolved.
    pub fn resolve(
        workspace_override: Option<PathBuf>,
        convenios_override: Option<PathBuf>,
    ) -> Result<Self> {
        let workspace = match workspace_override.or_else(|| env_root("AGREEMLY_WORKSPACE")) {
            Some(path) => absolutize(path)?,
            None => absolutize(documents_dir()?.join("Agreemly"))?,
        };
        let convenios_root = match convenios_override.or_else(|| env_root("AGREEMLY_CONVENIOS_DIR"))
        {
            Some(path) => absolutize(path)?,
            None => absolutize(documents_dir()?.join("Convênios"))?,
        };
        Ok(Self {
            workspace,
            convenios_root,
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
    ///
    /// A missing `config.toml` yields defaults; a malformed one is an
    /// error (never silently replaced by defaults).
    pub fn load_ocr_config(&self) -> Result<OcrConfig> {
        let mut config = self.load_file_config()?.ocr.unwrap_or_default();
        config.apply_env_overrides();
        Ok(config)
    }

    /// Loads `[scanner]` settings. A missing `config.toml` yields
    /// defaults; a malformed one is an error.
    pub fn load_scanner_config(&self) -> Result<ScannerConfig> {
        let mut config = self.load_file_config()?.scanner.unwrap_or_default();
        config.apply_env_overrides()?;
        if config.dpi == 0 {
            return Err(CoreError::InvalidScannerSettings(
                "scanner dpi must be greater than zero".to_owned(),
            ));
        }
        Ok(config)
    }

    fn load_file_config(&self) -> Result<FileConfig> {
        match fs::read_to_string(self.config_path()) {
            Ok(text) => {
                toml::from_str::<FileConfig>(&text).map_err(|error| CoreError::InvalidField {
                    name: "config".to_owned(),
                    reason: format!("invalid config.toml: {error}"),
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
            Err(error) => Err(error.into()),
        }
    }
}

fn env_root(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn absolutize(path: PathBuf) -> Result<PathBuf> {
    Ok(std::path::absolute(path)?)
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
    fn apply_env_overrides(&mut self) -> Result<()> {
        if let Ok(value) = env::var("AGREEMLY_SCANNER_URL")
            && !value.is_empty()
        {
            self.device_url = Some(value);
        }
        if let Ok(value) = env::var("AGREEMLY_SCANNER_SOURCE")
            && !value.is_empty()
        {
            self.source = value;
        }
        if let Ok(value) = env::var("AGREEMLY_SCANNER_DPI")
            && !value.trim().is_empty()
        {
            let dpi: u32 = value.trim().parse().map_err(|_| {
                CoreError::InvalidScannerSettings(format!("invalid AGREEMLY_SCANNER_DPI '{value}'"))
            })?;
            if dpi == 0 {
                return Err(CoreError::InvalidScannerSettings(
                    "AGREEMLY_SCANNER_DPI must be greater than zero".to_owned(),
                ));
            }
            self.dpi = dpi;
        }
        Ok(())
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
        if let Some(value) = env::var_os("AGREEMLY_OCR_MODEL_DIR").filter(|v| !v.is_empty()) {
            self.model_dir = Some(PathBuf::from(value));
        }
    }
}

#[derive(Debug, Default, Deserialize)]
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

#[cfg(test)]
mod tests {
    use super::*;

    fn paths_with_config(contents: Option<&str>) -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = Paths::with_roots(dir.path().join("ws"), dir.path().join("conv"));
        if let Some(contents) = contents {
            fs::create_dir_all(&paths.workspace).expect("workspace dir");
            fs::write(paths.config_path(), contents).expect("write config");
        }
        (dir, paths)
    }

    #[test]
    fn missing_config_yields_defaults() {
        let (_dir, paths) = paths_with_config(None);
        let scanner = paths.load_scanner_config().expect("defaults");
        assert_eq!(scanner.source, "auto");
        assert_eq!(scanner.dpi, 300);
        let ocr = paths.load_ocr_config().expect("ocr defaults");
        assert!(ocr.model_dir.is_none());
    }

    #[test]
    fn malformed_config_is_an_error_not_defaults() {
        let (_dir, paths) = paths_with_config(Some("[scanner\ndevice_url = "));
        assert!(paths.load_scanner_config().is_err());
        assert!(paths.load_ocr_config().is_err());
    }

    #[test]
    fn wrongly_typed_config_value_is_an_error() {
        let (_dir, paths) = paths_with_config(Some("[scanner]\ndpi = \"300\"\n"));
        assert!(paths.load_scanner_config().is_err());
    }

    #[test]
    fn resolve_prefers_flag_then_env_per_root() {
        // SAFETY: this single test mutates these two variables and
        // removes them before asserting; no other test in this binary
        // reads AGREEMLY_WORKSPACE/AGREEMLY_CONVENIOS_DIR (all other
        // tests use explicit with_roots temp paths).
        unsafe {
            env::set_var("AGREEMLY_WORKSPACE", "env-ws");
            env::set_var("AGREEMLY_CONVENIOS_DIR", "env-conv");
        }
        let resolved = Paths::resolve(Some(PathBuf::from("flag-ws")), None).expect("resolve");
        unsafe {
            env::remove_var("AGREEMLY_WORKSPACE");
            env::remove_var("AGREEMLY_CONVENIOS_DIR");
        }
        assert!(resolved.workspace.ends_with("flag-ws"), "{resolved:?}");
        assert!(resolved.workspace.is_absolute(), "{resolved:?}");
        assert!(
            resolved.convenios_root.ends_with("env-conv"),
            "{resolved:?}"
        );
        assert!(resolved.convenios_root.is_absolute(), "{resolved:?}");
    }

    #[test]
    fn valid_config_sections_load() {
        let (_dir, paths) = paths_with_config(Some(
            "[scanner]\ndevice_url = \"http://192.0.2.10\"\nsource = \"adf\"\ndpi = 200\n\n[ocr]\nmodel_dir = \"/tmp/models\"\n",
        ));
        let scanner = paths.load_scanner_config().expect("scanner config");
        assert_eq!(scanner.device_url.as_deref(), Some("http://192.0.2.10"));
        assert_eq!(scanner.source, "adf");
        assert_eq!(scanner.dpi, 200);
        let ocr = paths.load_ocr_config().expect("ocr config");
        assert_eq!(ocr.model_dir, Some(PathBuf::from("/tmp/models")));
    }
}
