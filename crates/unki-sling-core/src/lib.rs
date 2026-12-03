//! Core engine for Unki Sling.
//!
//! Everything that is not Tauri-specific lives here: configuration storage,
//! secret handling, SSH transport, source planning, the deploy pipeline,
//! watching, checks, health checks and job bookkeeping.
//!
//! The crate exposes typed errors and never panics on user input.

pub mod check;
pub mod config;
pub mod deploy;
pub mod error;
pub mod health;
pub mod jobs;
mod process;
pub mod secret;
pub mod source;
pub mod ssh;
pub mod watch;

pub use error::{Error, Result};

/// Default keychain service name used for all secrets.
pub const SECRET_SERVICE: &str = "unki-sling";

/// Version reported by the desktop app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
