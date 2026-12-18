//! Lines for whoever runs the game: a script's `print`, warnings, errors.
//!
//! Natively [`info`] goes to stdout and [`warn`] and [`error`] to stderr,
//! as `println!` and `eprintln!` would. On the web (`wasm32`) Rust's own
//! stdout and stderr go nowhere, so the runner installs the page's
//! console with [`set_sink`] (`ember-render-macroquad` gives miniquad's
//! `console.log`, `console.warn` and `console.error`); until then the
//! lines go where `println!` would.
//!
//! The [`log_info!`](crate::log_info), [`log_warn!`](crate::log_warn) and
//! [`log_error!`](crate::log_error) macros take `format!` arguments.

use std::sync::OnceLock;

/// How serious a line is: the console colours and filters by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// What a game says on purpose: a script's `print`.
    Info,
    /// Something is off, the game goes on: a missing file, a typo.
    Warn,
    /// Something stopped: a script, a scene, the project.
    Error,
}

static SINK: OnceLock<fn(Level, &str)> = OnceLock::new();

/// Send every line to `sink` instead of stdout and stderr. The first
/// call wins; later ones change nothing.
pub fn set_sink(sink: fn(Level, &str)) {
    let _ = SINK.set(sink);
}

/// Write `line` at `level`.
pub fn line(level: Level, line: &str) {
    match (SINK.get(), level) {
        (Some(sink), _) => sink(level, line),
        (None, Level::Info) => println!("{line}"),
        (None, _) => eprintln!("{line}"),
    }
}

/// Write `line` for the player to read: stdout natively.
pub fn info(text: &str) {
    line(Level::Info, text);
}

/// Write a warning: stderr natively.
pub fn warn(text: &str) {
    line(Level::Warn, text);
}

/// Write an error: stderr natively.
pub fn error(text: &str) {
    line(Level::Error, text);
}

/// [`info`](crate::log::info) with `format!` arguments.
#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => { $crate::log::info(&::std::format!($($arg)*)) };
}

/// [`warn`](crate::log::warn) with `format!` arguments.
#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => { $crate::log::warn(&::std::format!($($arg)*)) };
}

/// [`error`](crate::log::error) with `format!` arguments.
#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => { $crate::log::error(&::std::format!($($arg)*)) };
}
