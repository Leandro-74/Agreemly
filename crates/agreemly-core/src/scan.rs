//! Scanning backends.
//!
//! The production backend links the StepBrother crates directly
//! (`stepbrother-escl`): device capabilities are read first, settings are
//! validated against them, and pages stream back until the batch ends.
//! Tests use in-memory fakes implementing [`ScannerBackend`].

use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use stepbrother_core::{ColorMode, ScanSettings, ScanSource};
use stepbrother_escl::{AdfState, DiscoveredScanner, EsclClient};

use crate::{CoreError, Result};

/// One scanned page as returned by a backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedPage {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// Physical source requested for a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanSourceChoice {
    Platen,
    Adf,
    AdfDuplex,
    /// ADF when paper is loaded, flatbed otherwise (resolved per device).
    Auto,
}

impl ScanSourceChoice {
    pub fn parse(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "platen" | "flatbed" | "vidro" => Ok(Self::Platen),
            "adf" | "feeder" => Ok(Self::Adf),
            "adf-duplex" | "adf_duplex" | "duplex" => Ok(Self::AdfDuplex),
            "auto" => Ok(Self::Auto),
            other => Err(CoreError::InvalidScannerSettings(format!(
                "unknown scan source '{other}' (expected auto, platen, adf or adf-duplex)"
            ))),
        }
    }
}

/// Options shared by every backend.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub source: ScanSourceChoice,
    pub dpi: u32,
    /// `color`, `grayscale` or `black-and-white`.
    pub color: String,
    pub page_size: String,
}

impl ScanOptions {
    fn color_mode(&self) -> Result<ColorMode> {
        match self.color.trim().to_ascii_lowercase().as_str() {
            "color" => Ok(ColorMode::Color),
            "grayscale" | "greyscale" => Ok(ColorMode::Grayscale),
            "black-and-white" | "black_and_white" | "bw" => Ok(ColorMode::BlackAndWhite),
            other => Err(CoreError::InvalidScannerSettings(format!(
                "unknown color mode '{other}' (expected color, grayscale or black-and-white)"
            ))),
        }
    }
}

/// A device that can deliver scanned pages.
#[async_trait]
pub trait ScannerBackend: Send + Sync {
    async fn scan(&self, options: &ScanOptions) -> Result<Vec<ScannedPage>>;
}

/// Production backend talking eSCL/AirScan to one scanner via StepBrother.
#[derive(Debug, Clone)]
pub struct StepBrotherScanner {
    device_url: String,
}

impl StepBrotherScanner {
    pub fn new(device_url: impl Into<String>) -> Self {
        Self {
            device_url: device_url.into(),
        }
    }

    pub fn device_url(&self) -> &str {
        &self.device_url
    }
}

fn scanner_error(error: stepbrother_core::ScannerError) -> CoreError {
    CoreError::Scanner(error.to_string())
}

/// Safety caps against a misbehaving LAN scanner streaming unbounded
/// data into memory (per page bytes, and pages per batch).
const MAX_PAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_PAGES: usize = 256;

#[async_trait]
impl ScannerBackend for StepBrotherScanner {
    async fn scan(&self, options: &ScanOptions) -> Result<Vec<ScannedPage>> {
        let client = EsclClient::new(&self.device_url).map_err(scanner_error)?;
        let source = match options.source {
            ScanSourceChoice::Auto => {
                let status = client.status().await.map_err(scanner_error)?;
                match status.adf_state {
                    Some(AdfState::Loaded | AdfState::Processing) => ScanSource::AdfSimplex,
                    Some(AdfState::Jam) => {
                        return Err(CoreError::Scanner(
                            "ADF jammed; clear the feeder and retry".to_owned(),
                        ));
                    }
                    _ => ScanSource::Platen,
                }
            }
            ScanSourceChoice::Platen => ScanSource::Platen,
            ScanSourceChoice::Adf => ScanSource::AdfSimplex,
            ScanSourceChoice::AdfDuplex => ScanSource::AdfDuplex,
        };
        let capabilities = client.capabilities().await.map_err(scanner_error)?;
        let settings = ScanSettings {
            source,
            resolution_dpi: options.dpi,
            color_mode: options.color_mode()?,
            page_size: options.page_size.clone(),
            output_format: "jpeg".to_owned(),
        };
        let job = client
            .start_scan_with_capabilities(&capabilities, &settings)
            .await
            .map_err(scanner_error)?;
        // Every exit path below cancels the job: a stream error must
        // not leave the scanner holding an active ScanJob.
        let mut pages = Vec::new();
        let mut fetch_error: Option<CoreError> = None;
        'fetch: loop {
            match client.next_document(&job).await {
                Ok(Some(mut document)) => {
                    if pages.len() >= MAX_PAGES {
                        fetch_error = Some(CoreError::Scanner(format!(
                            "scanner returned more than {MAX_PAGES} pages"
                        )));
                        break 'fetch;
                    }
                    if document.content_length.is_some_and(|length| {
                        u64::try_from(MAX_PAGE_BYTES).is_ok_and(|cap| length > cap)
                    }) {
                        fetch_error = Some(CoreError::Scanner(format!(
                            "scanned page exceeds the {MAX_PAGE_BYTES}-byte safety cap"
                        )));
                        break 'fetch;
                    }
                    let content_type = document.content_type.clone();
                    let mut bytes = Vec::new();
                    while let Some(chunk) = document.stream.next().await {
                        match chunk {
                            Ok(chunk) => {
                                if bytes.len() + chunk.len() > MAX_PAGE_BYTES {
                                    fetch_error = Some(CoreError::Scanner(format!(
                                        "scanned page exceeds the {MAX_PAGE_BYTES}-byte safety cap"
                                    )));
                                    break 'fetch;
                                }
                                bytes.extend_from_slice(&chunk);
                            }
                            Err(error) => {
                                fetch_error = Some(scanner_error(error));
                                break 'fetch;
                            }
                        }
                    }
                    pages.push(ScannedPage {
                        bytes,
                        content_type,
                    });
                }
                Ok(None) => break,
                Err(error) => {
                    fetch_error = Some(scanner_error(error));
                    break;
                }
            }
        }
        let _ = client.cancel(&job).await;
        if let Some(error) = fetch_error {
            return Err(error);
        }
        if pages.is_empty() {
            return Err(CoreError::EmptyScan);
        }
        Ok(pages)
    }
}

/// Discovers eSCL scanners on the LAN by listening to mDNS announcements.
///
/// This is blocking (passive listening for `timeout`); call it from
/// `spawn_blocking` in async code.
pub fn discover_scanners(timeout: Duration) -> Result<Vec<DiscoveredScanner>> {
    stepbrother_escl::discover(timeout).map_err(scanner_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_source_aliases() {
        assert_eq!(
            ScanSourceChoice::parse("adf").expect("adf"),
            ScanSourceChoice::Adf
        );
        assert_eq!(
            ScanSourceChoice::parse("ADF-Duplex").expect("duplex"),
            ScanSourceChoice::AdfDuplex
        );
        assert_eq!(
            ScanSourceChoice::parse("platen").expect("platen"),
            ScanSourceChoice::Platen
        );
        assert!(ScanSourceChoice::parse("usb").is_err());
    }
}
