//! The user-facing Deployment model.
//!
//! A deployment is the combination of a local folder, a server and a remote
//! path. Internally it is still stored as a project plus a target, so existing
//! data and the CLI keep working.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::check::{self, CheckPreset};
use crate::config::models::{
    AuthType, CheckSpec, HealthSpec, ManifestEntry, NewlinePolicy, Project, Run, RunKind,
    RunStatus, Server, SourceMode, Target,
};
use crate::deploy::paths::validate_remote_root;
use crate::error::{Error, Result};
use crate::source::{PathMatcher, SourceFile, effective_mode, plan_sources};

fn default_port() -> u16 {
    22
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

/// Everything the UI sends to create or update a deployment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentDraft {
    /// Existing target id for an update; absent for a new deployment.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub local_path: String,
    #[serde(default)]
    pub remote_path: String,
    #[serde(default)]
    pub source_mode: SourceMode,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub newline: NewlinePolicy,
    #[serde(default)]
    pub checks: Vec<CheckSpec>,
    #[serde(default)]
    pub apply_permissions: bool,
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
    pub post_commands: Vec<String>,
    #[serde(default)]
    pub health: Option<HealthSpec>,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub watch: bool,
}

impl Default for DeploymentDraft {
    fn default() -> Self {
        Self {
            id: None,
            name: String::new(),
            local_path: String::new(),
            remote_path: String::new(),
            source_mode: SourceMode::Auto,
            include: Vec::new(),
            exclude: Vec::new(),
            newline: NewlinePolicy::Preserve,
            checks: Vec::new(),
            apply_permissions: false,
            owner: None,
            group_name: None,
            dir_mode: default_dir_mode(),
            file_mode: default_file_mode(),
            exec_mode: default_exec_mode(),
            post_commands: Vec::new(),
            health: None,
            protected: false,
            watch: false,
        }
    }
}

impl DeploymentDraft {
    pub fn normalized_name(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
        Path::new(&self.local_path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Deployment".into())
    }

    pub fn validate(&self) -> Result<()> {
        if self.local_path.trim().is_empty() {
            return Err(Error::InvalidInput("choose a local folder".into()));
        }
        let root = Path::new(&self.local_path);
        if !root.exists() {
            return Err(Error::InvalidInput(format!(
                "local folder does not exist: {}",
                root.display()
            )));
        }
        if !root.is_dir() {
            return Err(Error::InvalidInput(format!(
                "local path is not a folder: {}",
                root.display()
            )));
        }
        validate_remote_root(self.remote_path.trim())?;
        PathMatcher::new(&self.include, &self.exclude)?;
        for (label, mode) in [
            ("directory", &self.dir_mode),
            ("file", &self.file_mode),
            ("executable", &self.exec_mode),
        ] {
            if self.apply_permissions && !crate::config::models::is_valid_mode(mode) {
                return Err(Error::InvalidInput(format!(
                    "invalid {label} mode {mode:?}; use octal 0-7777"
                )));
            }
        }
        Ok(())
    }

    pub fn to_project(&self, id: impl Into<String>) -> Project {
        Project {
            id: id.into(),
            name: self.normalized_name(),
            local_path: self.local_path.clone(),
            source_mode: self.source_mode,
            include: self.include.clone(),
            exclude: self.exclude.clone(),
            newline: self.newline,
            created_at: String::new(),
        }
        .prepared()
    }

    pub fn update_project(&self, project: &Project) -> Project {
        let mut project = project.clone();
        project.name = self.normalized_name();
        project.local_path = self.local_path.clone();
        project.source_mode = self.source_mode;
        project.include = self.include.clone();
        project.exclude = self.exclude.clone();
        project.newline = self.newline;
        project
    }

    pub fn apply_to_target(&self, target: &mut Target) {
        target.name = self.normalized_name();
        target.remote_path = self.remote_path.trim().to_owned();
        target.owner = self.owner.clone();
        target.group_name = self.group_name.clone();
        target.dir_mode = self.dir_mode.clone();
        target.file_mode = self.file_mode.clone();
        target.exec_mode = self.exec_mode.clone();
        target.apply_permissions = self.apply_permissions;
        target.checks = self.checks.clone();
        target.post_commands = self.post_commands.clone();
        target.watch = self.watch;
        target.protected = self.protected;
        target.health = self.health.clone();
    }
}

/// How the wizard chooses a server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeploymentServerInput {
    Existing {
        id: String,
    },
    New {
        #[serde(default)]
        name: String,
        host: String,
        #[serde(default = "default_port")]
        port: u16,
        username: String,
        #[serde(default)]
        auth_type: AuthType,
        #[serde(default)]
        key_path: Option<String>,
        #[serde(default)]
        sudo: Option<String>,
        #[serde(default)]
        secret: Option<String>,
        #[serde(default)]
        host_key_fingerprint: Option<String>,
    },
}

impl DeploymentServerInput {
    pub fn to_server(&self) -> Result<Server> {
        match self {
            Self::Existing { id } => Err(Error::InvalidInput(format!(
                "existing server {id} must be loaded from storage"
            ))),
            Self::New {
                name,
                host,
                port,
                username,
                auth_type,
                key_path,
                sudo,
                host_key_fingerprint,
                ..
            } => {
                let mut server = Server::new(
                    if name.trim().is_empty() { host } else { name },
                    host,
                    username,
                );
                server.port = *port;
                server.auth_type = *auth_type;
                server.key_path = key_path.clone();
                server.sudo = sudo.clone();
                server.host_key_fingerprint = host_key_fingerprint.clone();
                Ok(server.prepared())
            }
        }
    }

    pub fn embedded_secret(&self) -> Option<&str> {
        match self {
            Self::Existing { .. } => None,
            Self::New { secret, .. } => secret.as_deref().filter(|value| !value.is_empty()),
        }
    }
}

/// The request used by `save_deployment`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentRequest {
    pub deployment: DeploymentDraft,
    pub server: DeploymentServerInput,
}

/// A compact run record for cards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunLite {
    pub id: String,
    pub kind: RunKind,
    pub status: RunStatus,
    pub started_at: String,
    pub added: i64,
    pub changed: i64,
    pub deleted: i64,
    pub bytes: i64,
}

impl From<Run> for RunLite {
    fn from(run: Run) -> Self {
        Self {
            id: run.id,
            kind: run.kind,
            status: run.status,
            started_at: run.started_at,
            added: run.added,
            changed: run.changed,
            deleted: run.deleted,
            bytes: run.bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    Ok,
    Failed,
    Running,
    Never,
    Cancelled,
}

/// The list/card representation of a deployment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentSummary {
    pub id: String,
    pub name: String,
    pub local_path: String,
    pub remote_path: String,
    pub server_id: String,
    pub server_name: String,
    pub server_host: String,
    pub server_username: String,
    pub source_mode: SourceMode,
    pub watch: bool,
    pub protected: bool,
    pub last_run: Option<RunLite>,
    pub status: DeploymentStatus,
}

impl DeploymentSummary {
    pub fn from_parts(
        target: &Target,
        project: &Project,
        server: &Server,
        run: Option<Run>,
    ) -> Self {
        let last_run = run.map(RunLite::from);
        let status = match &last_run {
            None => DeploymentStatus::Never,
            Some(run) => match run.status {
                RunStatus::Ok => DeploymentStatus::Ok,
                RunStatus::Failed => DeploymentStatus::Failed,
                RunStatus::Running => DeploymentStatus::Running,
                RunStatus::Cancelled => DeploymentStatus::Cancelled,
            },
        };
        Self {
            id: target.id.clone(),
            name: target.name.clone(),
            local_path: project.local_path.clone(),
            remote_path: target.remote_path.clone(),
            server_id: server.id.clone(),
            server_name: server.name.clone(),
            server_host: server.host.clone(),
            server_username: server.username.clone(),
            source_mode: project.source_mode,
            watch: target.watch,
            protected: target.protected,
            last_run,
            status,
        }
    }
}

/// Full detail for the deployment page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentDetail {
    pub summary: DeploymentSummary,
    pub target: Target,
    pub project: Project,
    pub server: Server,
}

/// What the folder step shows before creating anything.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourcePreview {
    pub mode: SourceMode,
    pub file_count: usize,
    pub total_bytes: u64,
    pub sample: Vec<String>,
    pub uses_gitignore: bool,
    pub detected_checks: Vec<CheckSpec>,
    pub warnings: Vec<String>,
}

/// Detect check presets from a file list.
pub fn detect_checks(files: &[SourceFile]) -> Vec<CheckSpec> {
    let mut php = false;
    let mut node = false;
    let mut python = false;
    let mut shell = false;

    for file in files {
        let lower = file.rel_path.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        if name == "composer.json" || lower.ends_with(".php") {
            php = true;
        }
        if name == "package.json" || lower.ends_with(".js") || lower.ends_with(".mjs") {
            node = true;
        }
        if lower.ends_with(".py") {
            python = true;
        }
        if lower.ends_with(".sh") || lower.ends_with(".bash") {
            shell = true;
        }
    }

    let mut checks = Vec::new();
    let mut push = |enabled: bool, preset: &CheckPreset| {
        if enabled {
            checks.push(CheckSpec::new(preset.label, preset.command));
        }
    };
    push(php, &check::PHP);
    push(node, &check::NODE);
    push(python, &check::PYTHON);
    push(shell, &check::SHELL);
    checks
}

/// Plan a folder for the wizard without creating a deployment.
pub fn preview_sources(draft: &DeploymentDraft) -> Result<SourcePreview> {
    let project = draft.to_project("preview");
    let set = plan_sources(&project)?;
    let mode = effective_mode(&project, &project.root());
    let sample = set
        .files
        .iter()
        .take(200)
        .map(|file| file.rel_path.clone())
        .collect();
    let mut warnings = Vec::new();
    if mode == SourceMode::Files {
        warnings.push("Not a git repository, so .gitignore is not used.".into());
    }
    if set.files.is_empty() {
        warnings.push("No deployable files were found in this folder.".into());
    }
    Ok(SourcePreview {
        mode,
        file_count: set.files.len(),
        total_bytes: set.total_bytes(),
        sample,
        uses_gitignore: mode == SourceMode::Git,
        detected_checks: detect_checks(&set.files),
        warnings,
    })
}

/// Used by the UI to show the internal project/target split as one thing.
pub fn manifest_size(manifest: &[ManifestEntry]) -> u64 {
    manifest.iter().map(|entry| entry.size.max(0) as u64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn draft_for(dir: &Path) -> DeploymentDraft {
        DeploymentDraft {
            name: "Site".into(),
            local_path: dir.to_string_lossy().into_owned(),
            remote_path: "/srv/site".into(),
            newline: NewlinePolicy::Lf,
            ..DeploymentDraft::default()
        }
    }

    #[test]
    fn preview_detects_git_and_checks() {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        fs::write(dir.path().join("index.php"), b"<?php").unwrap();
        fs::write(dir.path().join("app.js"), b"x").unwrap();
        let preview = preview_sources(&draft_for(dir.path())).unwrap();
        assert_eq!(preview.mode, SourceMode::Git);
        assert!(preview.uses_gitignore);
        assert_eq!(preview.file_count, 2);
        assert_eq!(preview.detected_checks.len(), 2);
    }

    #[test]
    fn preview_warns_for_plain_folders() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("index.php"), b"<?php").unwrap();
        let preview = preview_sources(&draft_for(dir.path())).unwrap();
        assert_eq!(preview.mode, SourceMode::Files);
        assert!(!preview.uses_gitignore);
        assert!(
            preview
                .warnings
                .iter()
                .any(|warning| warning.contains(".gitignore"))
        );
    }

    #[test]
    fn validation_requires_a_folder_and_remote_root() {
        let dir = tempfile::tempdir().unwrap();
        let mut draft = draft_for(dir.path());
        assert!(draft.validate().is_ok());
        draft.remote_path = "relative".into();
        assert!(draft.validate().is_err());
        draft.remote_path = "/srv/site".into();
        draft.local_path = "/definitely/not/here".into();
        assert!(draft.validate().is_err());
    }

    #[test]
    fn names_fall_back_to_the_folder_name() {
        let draft = DeploymentDraft {
            local_path: "/home/me/project".into(),
            ..DeploymentDraft::default()
        };
        assert_eq!(draft.normalized_name(), "project");
    }
}
