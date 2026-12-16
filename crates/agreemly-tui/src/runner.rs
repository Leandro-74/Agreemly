//! Terminal setup, event loop and the background scan worker.

use std::io::{self, IsTerminal};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use agreemly_core::intake::{PreparedScan, prepare_scan};
use agreemly_core::scan::StepBrotherScanner;
use agreemly_core::store::Store;
use agreemly_core::{CoreError, Paths, UnavailableOcr};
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
                let scanner = StepBrotherScanner::new(job.device_url);
                runtime.block_on(prepare_scan(
                    &paths,
                    &store,
                    &scanner,
                    &UnavailableOcr,
                    job.request,
                ))
            });
        let _ = sender.send(outcome);
    });
    receiver
}

/// Opens the interface for the given workspace until the operator quits.
pub fn run(paths: Paths, store: Store) -> io::Result<()> {
    if !io::stdout().is_terminal() {
        return Err(io::Error::other(
            "the terminal interface requires an interactive terminal",
        ));
    }
    let scanner = paths.load_scanner_config();
    let mut app = App::new(paths, store, scanner).map_err(io::Error::other)?;

    let mut terminal = ratatui::try_init()?;
    let _guard = TerminalGuard;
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
