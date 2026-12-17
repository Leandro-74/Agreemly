//! Terminal setup, event loop and the background scan worker.

use std::io::{self, IsTerminal};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use agreemly_core::intake::{PreparedScan, prepare_scan};
use agreemly_core::scan::StepBrotherScanner;
use agreemly_core::store::Store;
use agreemly_core::{CoreError, OcrEngine, Paths, UnavailableOcr};
use crossterm::event::{self, Event};

use crate::app::{App, ScanJob};
use crate::ui;

const POLL_INTERVAL: Duration = Duration::from_millis(100);

type ScanOutcome = agreemly_core::Result<PreparedScan>;

/// Restores the terminal when dropped, on every exit path.
struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

/// Runs the scan on a worker thread with its own async runtime so the
/// event loop keeps handling keys and redraws.
fn spawn_scan(paths: Paths, store: Store, job: ScanJob) -> Receiver<ScanOutcome> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let outcome = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(CoreError::Io)
            .and_then(|runtime| {
                let ocr = scan_ocr_engine(&paths)?;
                let scanner = StepBrotherScanner::new(job.device_url);
                runtime.block_on(prepare_scan(
                    &paths,
                    &store,
                    &scanner,
                    ocr.as_ref(),
                    job.request,
                ))
            });
        let _ = sender.send(outcome);
    });
    receiver
}

/// Picks the scanned-page OCR engine: PP-OCR when the `ocr` feature is
/// enabled and `[ocr] model_dir` is configured, otherwise the
/// placeholder (no proposals). A configured-but-broken model directory
/// — or a configured `model_dir` in a build without the `ocr` feature —
/// is an error, never a silent fallback.
fn scan_ocr_engine(paths: &Paths) -> agreemly_core::Result<Box<dyn OcrEngine>> {
    if let Some(model_dir) = paths.load_ocr_config()?.model_dir {
        #[cfg(feature = "ocr")]
        return Ok(Box::new(agreemly_core::PpOcrEngine::new(&model_dir)?));
        #[cfg(not(feature = "ocr"))]
        {
            let _ = model_dir;
            return Err(CoreError::Ocr(
                "OCR model_dir is configured but this build lacks the ocr feature (rebuild with --features ocr)"
                    .to_owned(),
            ));
        }
    }
    Ok(Box::new(UnavailableOcr))
}

/// Opens the interface for the given workspace until the operator quits.
pub fn run(paths: Paths, store: Store) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(
            "the terminal interface requires an interactive terminal",
        ));
    }
    let scanner = paths.load_scanner_config().map_err(io::Error::other)?;
    let mut app = App::new(paths, store, scanner).map_err(io::Error::other)?;

    let _guard = TerminalGuard;
    let mut terminal = ratatui::try_init()?;
    let mut pending: Option<Receiver<ScanOutcome>> = None;

    while !app.should_quit {
        terminal.draw(|frame| ui::draw(frame, &app))?;

        if let Some(receiver) = &pending {
            match receiver.try_recv() {
                Ok(outcome) => {
                    pending = None;
                    app.on_scan_finished(outcome);
                    continue;
                }
                Err(TryRecvError::Disconnected) => {
                    pending = None;
                    app.on_scan_lost();
                    continue;
                }
                Err(TryRecvError::Empty) => app.tick = app.tick.wrapping_add(1),
            }
        }

        if event::poll(POLL_INTERVAL)?
            && let Event::Key(key) = event::read()?
            && let Some(job) = app.handle_key(key)
        {
            pending = Some(spawn_scan(app.paths().clone(), app.store().clone(), job));
        }
    }
    Ok(())
}
