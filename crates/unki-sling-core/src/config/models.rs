//! Persisted data structures.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// How a server authenticates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthType {
    #[default]
    KeyFile,
    KeyText,
    Password,
    Agent,
}

impl AuthType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeyFile => "key_file",
            Self::KeyText => "key_text",
            Self::Password => "password",
            Self::Agent => "agent",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::KeyFile => "Key file",
            Self::KeyText => "Pasted key",
            Self::Password => "Password",
            Self::Agent => "SSH agent",
        }
    }

    pub fn requires_secret(self) -> bool {
        matches!(self, Self::KeyText | Self::Password)
    }
}

impl FromStr for AuthType {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "key_file" => Ok(Self::KeyFile),
            "key_text" => Ok(Self::KeyText),
            "password" => Ok(Self::Password),
            "agent" => Ok(Self::Agent),
            other => Err(Error::InvalidInput(format!("unknown auth type {other:?}"))),
        }
    }
}

/// Where the file list for a project comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceMode {
    #[default]
    Auto,
    Git,
    Files,
}

impl SourceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Git => "git",
            Self::Files => "files",
        }
    }
}

impl FromStr for SourceMode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "auto" => Ok(Self::Auto),
            "git" => Ok(Self::Git),
            "files" => Ok(Self::Files),
            other => Err(Error::InvalidInput(format!(
                "unknown source mode {other:?}"
            ))),
        }
    }
}

/// Newline handling applied while staging.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewlinePolicy {
    #[default]
    Preserve,
    Lf,
}

impl NewlinePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preserve => "preserve",
            Self::Lf => "lf",
        }
    }
}

impl FromStr for NewlinePolicy {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "preserve" => Ok(Self::Preserve),
            "lf" => Ok(Self::Lf),
            other => Err(Error::InvalidInput(format!(
                "unknown newline policy {other:?}"
            ))),
        }
    }
}

/// A configured SSH endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub username: String,
    #[serde(default)]
    pub auth_type: AuthType,
    #[serde(default)]
    pub key_path: Option<String>,
    /// Keychain account UUID. The secret itself never touches the database.
    #[serde(default)]
    pub secret_ref: Option<String>,
    #[serde(default)]
    pub host_key_fingerprint: Option<String>,
    #[serde(default)]
    pub sudo: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

fn default_port() -> u16 {
    22
}

impl Server {
    pub fn new(
        name: impl Into<String>,
        host: impl Into<String>,
        username: impl Into<String>,
    ) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            host: host.into(),
            port: 22,
            username: username.into(),
            auth_type: AuthType::KeyFile,
            key_path: None,
            secret_ref: None,
            host_key_fingerprint: None,
            sudo: None,
            created_at: String::new(),
        }
    }

    /// Ensure identifiers and timestamps are populated before saving.
    pub fn prepared(mut self) -> Self {
        if self.id.trim().is_empty() {
            self.id = uuid::Uuid::new_v4().to_string();
        }
        if self.created_at.trim().is_empty() {
            self.created_at = now();
        }
        if self.port == 0 {
            self.port = 22;
        }
        self
    }

    pub fn is_root(&self) -> bool {
        self.username == "root"
    }
}

/// A local source tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub local_path: String,
    #[serde(default)]
    pub source_mode: SourceMode,
    /// Include globs. In git mode these are also passed as pathspec roots.
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub newline: NewlinePolicy,
    #[serde(default)]
    pub created_at: String,
}

impl Project {
    pub fn new(name: impl Into<String>, local_path: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            local_path: local_path.into(),
            source_mode: SourceMode::Auto,
            include: Vec::new(),
            exclude: Vec::new(),
            newline: NewlinePolicy::Preserve,
            created_at: String::new(),
        }
    }

    pub fn prepared(mut self) -> Self {
        if self.id.trim().is_empty() {
            self.id = uuid::Uuid::new_v4().to_string();
        }
        if self.created_at.trim().is_empty() {
            self.created_at = now();
        }
        self
    }

    pub fn root(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.local_path)
    }
}

/// A deployable combination of project, server and remote path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    #[serde(default)]
    pub id: String,
    pub project_id: String,
    pub server_id: String,
    pub name: String,
    pub remote_path: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default = "default_dir_mode")]
    pub dir_mode: String,
    #[serde(default = "default_file_mode")]
    pub file_mode: String,
    #[serde(default = "default_exec_mode")]
    pub exec_mode: String,
    #[serde(default)]
    pub apply_permissions: bool,
    #[serde(default)]
    pub checks: Vec<CheckSpec>,
    #[serde(default)]
    pub post_commands: Vec<String>,
    #[serde(default)]
    pub watch: bool,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub health: Option<HealthSpec>,
    #[serde(default)]
    pub created_at: String,
}

fn default_dir_mode() -> String {
    "755".into()
}

fn default_file_mode() -> String {
    "644".into()
}

fn default_exec_mode() -> String {
    "755".into()
}

impl Target {
    pub fn new(
        project_id: impl Into<String>,
        server_id: impl Into<String>,
        name: impl Into<String>,
        remote_path: impl Into<String>,
    ) -> Self {
        Self {
            id: String::new(),
            project_id: project_id.into(),
            server_id: server_id.into(),
            name: name.into(),
            remote_path: remote_path.into(),
            owner: None,
            group_name: None,
            dir_mode: default_dir_mode(),
            file_mode: default_file_mode(),
            exec_mode: default_exec_mode(),
            apply_permissions: false,
            checks: Vec::new(),
            post_commands: Vec::new(),
            watch: false,
            protected: false,
            health: None,
            created_at: String::new(),
        }
    }

    pub fn prepared(mut self) -> Self {
        if self.id.trim().is_empty() {
            self.id = uuid::Uuid::new_v4().to_string();
        }
        if self.created_at.trim().is_empty() {
            self.created_at = now();
        }
        self
    }

    /// Warnings that require user attention before deploying.
    pub fn permission_warnings(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        if self.apply_permissions {
            if self.owner.is_none() && self.group_name.is_none() {
                warnings
                    .push("Permissions are enabled but no owner or group is configured.".into());
            }
            for (label, mode) in [
                ("directory", &self.dir_mode),
                ("file", &self.file_mode),
                ("executable", &self.exec_mode),
            ] {
                if !is_valid_mode(mode) {
                    warnings.push(format!("Invalid {label} mode {mode:?}; use octal 0-7777."));
                }
            }
        }
        warnings
    }
}

/// Validate an octal permission string such as `755`.
pub fn is_valid_mode(mode: &str) -> bool {
    !mode.is_empty()
        && mode.len() <= 4
        && mode.chars().all(|c| ('0'..='7').contains(&c))
        && u32::from_str_radix(mode, 8).is_ok()
}

/// One command executed against the staged tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckSpec {
    #[serde(default)]
    pub name: String,
    pub command: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl CheckSpec {
    pub fn new(name: impl Into<String>, command: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
            enabled: true,
        }
    }
}

/// Post-deploy health checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthSpec {
    #[serde(default)]
    pub http_url: Option<String>,
    #[serde(default)]
    pub expected_status: Option<u16>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub remote_command: Option<String>,
}

fn default_timeout() -> u64 {
    15
}

impl Default for HealthSpec {
    fn default() -> Self {
        Self {
            http_url: None,
            expected_status: None,
            timeout_secs: default_timeout(),
            remote_command: None,
        }
    }
}

/// A file recorded as deployed to a target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub target_id: String,
    pub path: String,
    pub sha256: String,
    pub size: i64,
    pub executable: bool,
    pub deployed_at: String,
}

/// What kind of operation a run represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    Deploy,
    DryRun,
    Verify,
    Rollback,
}

impl RunKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::DryRun => "dry_run",
            Self::Verify => "verify",
            Self::Rollback => "rollback",
        }
    }
}

impl FromStr for RunKind {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "deploy" => Ok(Self::Deploy),
            "dry_run" => Ok(Self::DryRun),
            "verify" => Ok(Self::Verify),
            "rollback" => Ok(Self::Rollback),
            other => Err(Error::InvalidInput(format!("unknown run kind {other:?}"))),
        }
    }
}

/// Deploy mode requested by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunMode {
    Dry,
    Apply,
    Verify,
}

impl RunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dry => "dry",
            Self::Apply => "apply",
            Self::Verify => "verify",
        }
    }

    pub fn kind(self) -> RunKind {
        match self {
            Self::Dry => RunKind::DryRun,
            Self::Apply => RunKind::Deploy,
            Self::Verify => RunKind::Verify,
        }
    }
}

impl FromStr for RunMode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "dry" | "dry_run" | "dry-run" => Ok(Self::Dry),
            "apply" | "deploy" => Ok(Self::Apply),
            "verify" => Ok(Self::Verify),
            other => Err(Error::InvalidInput(format!("unknown run mode {other:?}"))),
        }
    }
}

/// Lifecycle state of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Ok,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Ok => "ok",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl FromStr for RunStatus {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "running" => Ok(Self::Running),
            "ok" => Ok(Self::Ok),
            "failed" => Ok(Self::Failed),
            "cancelled" => Ok(Self::Cancelled),
            other => Err(Error::InvalidInput(format!("unknown run status {other:?}"))),
        }
    }
}

/// A recorded operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub target_id: String,
    pub kind: RunKind,
    pub mode: RunMode,
    #[serde(default)]
    pub git_ref: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: RunStatus,
    pub added: i64,
    pub changed: i64,
    pub deleted: i64,
    pub pruned: i64,
    pub bytes: i64,
    pub log_path: Option<String>,
}

/// Rolling summary emitted with state events.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub added: i64,
    pub changed: i64,
    pub deleted: i64,
    pub pruned: i64,
    pub bytes: i64,
    #[serde(default)]
    pub message: String,
}

/// A git revision usable for rollback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub sha: String,
    pub short: String,
    pub date: String,
    pub subject: String,
}

/// Application-wide settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub max_concurrent_runs: u32,
    pub log_retention_days: u32,
    pub snapshots_enabled: bool,
    pub snapshot_retention: u32,
    pub autostart: bool,
    pub remote_stage_base: String,
    pub snapshot_path: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            max_concurrent_runs: 1,
            log_retention_days: 14,
            snapshots_enabled: false,
            snapshot_retention: 3,
            autostart: false,
            remote_stage_base: "/tmp".into(),
            snapshot_path: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_validate_octal() {
        assert!(is_valid_mode("755"));
        assert!(is_valid_mode("0640"));
        assert!(!is_valid_mode("888"));
        assert!(!is_valid_mode(""));
        assert!(!is_valid_mode("rwx"));
    }

    #[test]
    fn auth_type_round_trips() {
        for value in [
            AuthType::KeyFile,
            AuthType::KeyText,
            AuthType::Password,
            AuthType::Agent,
        ] {
            assert_eq!(AuthType::from_str(value.as_str()).unwrap(), value);
        }
    }

    #[test]
    fn preparing_fills_identity_and_timestamp() {
        let server = Server::new("test", "example.org", "root").prepared();
        assert!(!server.id.is_empty());
        assert!(!server.created_at.is_empty());
    }

    #[test]
    fn invalid_modes_produce_warnings() {
        let mut target = Target::new("p", "s", "t", "/srv/app");
        target.apply_permissions = true;
        target.dir_mode = "999".into();
        assert!(!target.permission_warnings().is_empty());
    }
}
