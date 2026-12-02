//! SSH transport built on `russh`.
//!
//! Host-key pinning is mandatory: a caller supplies the expected SHA-256
//! fingerprint. A connection with no expectation is only used by the
//! "test connection" flow, which returns the observed fingerprint so the user
//! can explicitly trust it.

mod client;

pub use client::{
    CommandOutput, HostKeyInfo, PrereqReport, SshAuth, SshClient, SshConfig, check_prereqs,
    shell_quote,
};
