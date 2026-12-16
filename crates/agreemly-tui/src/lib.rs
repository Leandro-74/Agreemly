//! Terminal interface for the Agreemly manual intake flow.
//!
//! The state model ([`app`]) and rendering ([`ui`]) are testable without a
//! terminal; [`run`] owns the terminal and the background scan worker. The
//! interface reaches the engine only through `agreemly-core` services.

pub mod app;
mod runner;
pub mod ui;

pub use runner::run;
