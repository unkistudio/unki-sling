#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Unki Sling desktop shell.
//!
//! Every command is a thin wrapper over `unki-sling-core`; long-running work is
//! spawned on the Tauri runtime so the window never blocks.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tokio_util::sync::CancellationToken;

use tracing_subscriber::EnvFilter;
use unki_sling_core::config::deployment::{
    DeploymentDetail, DeploymentRequest, DeploymentServerInput, DeploymentSummary, SourcePreview,
    preview_sources as preview_sources_core,
};
use unki_sling_core::config::models::{
    AppSettings, AuthType, Project, Revision, Run, RunMode, RunStatus, RunSummary, Server, Target,
};
use unki_sling_core::config::{AppPaths, Store};
use unki_sling_core::deploy::{
    DeployPlan, EventSink, LogStream, Pipeline, ResetOutcome, RunOptions, ssh_config_for_server,
};
use unki_sling_core::secret::SecretManager;
use unki_sling_core::ssh::{
    HostKeyInfo, PrereqReport, SshAuth, SshClient, SshConfig, check_prereqs,
};
use unki_sling_core::watch::{WatchService, WatchTrigger};

/// Set once the tray icon has been built. Closing the window only hides the app
/// when a tray exists to bring it back.
struct TrayAvailable(bool);

struct AppState {
    store: Store,
    secrets: Arc<SecretManager>,
    pipeline: Arc<Pipeline>,
    watch: Arc<WatchService>,
    paths: AppPaths,
    _log_guard: Option<tracing_appender::non_blocking::WorkerGuard>,
}

struct AppWatchTrigger {
    app: AppHandle,
}

impl WatchTrigger for AppWatchTrigger {
    fn trigger(&self, target_id: &str, paths: &[PathBuf]) {
        let app = self.app.clone();
        let target_id = target_id.to_owned();
        let paths = paths.to_vec();
        let _ = app.emit(
            "watch:event",
            serde_json::json!({ "target_id": target_id, "paths": paths }),
        );

        tauri::async_runtime::spawn(async move {
            let pipeline = {
                let state = app.state::<AppState>();
                Arc::clone(&state.pipeline)
            };

            // One active run per target: wait briefly for the previous run.
            for _ in 0..2400 {
                if !pipeline.jobs().is_target_busy(&target_id) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if pipeline.jobs().is_target_busy(&target_id) {
                notify(&app, "Watch deploy skipped: the target is still busy");
                return;
            }

            let run_id = uuid::Uuid::new_v4().to_string();
            let options = RunOptions {
                mode: RunMode::Apply,
                force: false,
                git_ref: None,
                allow_protected: false,
            };
            match pipeline
                .run_with_id(&run_id, &target_id, options, CancellationToken::new())
                .await
            {
                Ok(outcome) if outcome.run.status == RunStatus::Ok => {
                    notify(
                        &app,
                        &format!("Watch deploy finished: {}", outcome.plan.summary()),
                    );
                }
                Ok(outcome) => notify(
                    &app,
                    &format!("Watch deploy failed: {}", outcome.run.status.as_str()),
                ),
                Err(error) => notify(&app, &format!("Watch deploy failed: {error}")),
            }
        });
    }
}

fn notify(app: &AppHandle, body: &str) {
    let _ = app
        .notification()
        .builder()
        .title("Unki Sling")
        .body(body)
        .show();
}

fn init_logging(logs_dir: &Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(logs_dir).ok()?;
    let appender = tracing_appender::rolling::daily(logs_dir, "unki-sling.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
    Some(guard)
}

#[derive(Clone)]
struct TauriSink {
    app: AppHandle,
}

impl EventSink for TauriSink {
    fn log(&self, run_id: &str, stream: LogStream, line: &str) {
        let stream = match stream {
            LogStream::Stdout => "stdout",
            LogStream::Stderr => "stderr",
            LogStream::Info => "info",
        };
        let _ = self.app.emit(
            "deploy:log",
            serde_json::json!({ "run_id": run_id, "stream": stream, "line": line }),
        );
    }

    fn state(&self, run_id: &str, status: RunStatus, summary: &RunSummary) {
        let _ = self.app.emit(
            "deploy:state",
            serde_json::json!({ "run_id": run_id, "status": status.as_str(), "summary": summary }),
        );
    }

    fn host_key(&self, server_id: &str, host: &str, info: &HostKeyInfo) {
        let _ = self.app.emit(
            "hostkey:prompt",
            serde_json::json!({
                "server_id": server_id,
                "host": host,
                "algorithm": info.algorithm,
                "fingerprint": info.fingerprint,
            }),
        );
    }
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn expand_path(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}

fn preflight(
    state: &AppState,
    target_id: &str,
    mode: RunMode,
    allow_protected: bool,
) -> Result<(), String> {
    let target = state.store.get_target(target_id).map_err(err)?;
    let server = state.store.get_server(&target.server_id).map_err(err)?;
    if target.protected && mode == RunMode::Apply && !allow_protected {
        return Err(format!("target {} is protected", target.name));
    }
    if server.host_key_fingerprint.is_none() && mode != RunMode::Dry {
        return Err(format!(
            "host key for {} is not trusted yet; run Test connection and trust the fingerprint",
            server.host
        ));
    }
    if state.pipeline.jobs().is_target_busy(target_id) {
        return Err(format!("target {} already has an active run", target.name));
    }
    Ok(())
}

#[derive(Serialize)]
struct ServerTestResult {
    ok: bool,
    algorithm: String,
    fingerprint: String,
    trusted: bool,
    changed: bool,
    prereqs: PrereqReport,
    details: String,
}

#[derive(Serialize)]
struct RunDetail {
    run: Run,
    log_tail: String,
}

#[derive(Serialize)]
struct WatchStatus {
    target_id: String,
    name: String,
    watching: bool,
}

#[derive(Serialize)]
struct WatchOverview {
    items: Vec<WatchStatus>,
    paused: bool,
}

struct ResolvedServer {
    server: Server,
    created: bool,
    secret_ref: Option<String>,
}

#[derive(Serialize)]
struct PathsInfo {
    config_dir: String,
    data_dir: String,
    logs_dir: String,
    database: String,
}

#[derive(Serialize)]
struct VaultStatus {
    exists: bool,
    locked: bool,
    path: String,
}

#[tauri::command]
fn vault_status(state: State<'_, AppState>) -> VaultStatus {
    let path = state.secrets.vault_path().to_path_buf();
    VaultStatus {
        exists: path.exists(),
        locked: state.secrets.vault_locked(),
        path: path.display().to_string(),
    }
}

#[tauri::command]
fn unlock_vault(state: State<'_, AppState>, passphrase: String) -> Result<bool, String> {
    state.secrets.unlock_vault(&passphrase).map_err(err)?;
    Ok(true)
}

#[tauri::command]
fn list_servers(state: State<'_, AppState>) -> Result<Vec<Server>, String> {
    state.store.list_servers().map_err(err)
}

#[tauri::command]
fn save_server(
    state: State<'_, AppState>,
    mut server: Server,
    secret: Option<String>,
) -> Result<Server, String> {
    if let Some(value) = secret.filter(|value| !value.is_empty()) {
        let reference = server
            .secret_ref
            .clone()
            .unwrap_or_else(SecretManager::generate_ref);
        state.secrets.set(&reference, &value).map_err(err)?;
        server.secret_ref = Some(reference);
    }
    if server.auth_type.requires_secret() && server.secret_ref.is_none() {
        return Err(format!(
            "{} authentication requires a secret",
            server.auth_type.label()
        ));
    }
    if !server.id.is_empty()
        && let Ok(existing) = state.store.get_server(&server.id)
        && (existing.host != server.host || existing.port != server.port)
    {
        // A host key belongs to a host, not to a reusable name.
        server.host_key_fingerprint = None;
    }
    state.store.save_server(&server).map_err(err)
}

#[tauri::command]
fn delete_server(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let server = state.store.find_server(&id).map_err(err)?;
    state.store.delete_server(&server.id).map_err(err)?;
    if let Some(reference) = server.secret_ref {
        let _ = state.secrets.delete(&reference);
    }
    Ok(())
}

#[tauri::command]
async fn test_server(state: State<'_, AppState>, id: String) -> Result<ServerTestResult, String> {
    let server = state.store.find_server(&id).map_err(err)?;
    let stored = server.host_key_fingerprint.clone();
    let (mut config, _secrets) = ssh_config_for_server(&server, &state.secrets).map_err(err)?;
    // Test connection is the trust workflow: always probe the live key so a
    // changed fingerprint can be reviewed and re-trusted instead of silently
    // blocking the server forever.
    config.expected_fingerprint = None;
    let client = SshClient::connect(&config).await.map_err(err)?;
    let key = client.host_key().clone();
    let prereqs = check_prereqs(&client, &CancellationToken::new())
        .await
        .map_err(err)?;
    let details = prereqs.details.clone();
    let ok = prereqs.ok;
    let trusted = stored.as_deref() == Some(key.fingerprint.as_str());
    let changed = stored.is_some() && !trusted;
    client.disconnect().await.map_err(err)?;
    Ok(ServerTestResult {
        ok,
        algorithm: key.algorithm,
        fingerprint: key.fingerprint,
        trusted,
        changed,
        prereqs,
        details,
    })
}

#[tauri::command]
async fn trust_host_key(
    state: State<'_, AppState>,
    server_id: String,
    fingerprint: String,
) -> Result<(), String> {
    let server = state.store.find_server(&server_id).map_err(err)?;
    let (mut config, _secrets) = ssh_config_for_server(&server, &state.secrets).map_err(err)?;
    config.expected_fingerprint = Some(fingerprint.clone());
    match SshClient::connect(&config).await {
        Ok(client) => {
            let _ = client.disconnect().await;
        }
        Err(error) => {
            // Host-key verification happens before authentication. If only the
            // credentials failed, the supplied fingerprint was still proven by
            // the live server, so it is safe to pin.
            if !matches!(error, unki_sling_core::Error::AuthFailed { .. }) {
                return Err(err(error));
            }
        }
    }
    state
        .store
        .set_host_fingerprint(&server.id, &fingerprint)
        .map_err(err)
}

fn resolve_server(
    state: &AppState,
    input: &DeploymentServerInput,
) -> Result<ResolvedServer, String> {
    match input {
        DeploymentServerInput::Existing { id } => Ok(ResolvedServer {
            server: state.store.get_server(id).map_err(err)?,
            created: false,
            secret_ref: None,
        }),
        DeploymentServerInput::New { .. } => {
            let mut server = input.to_server().map_err(err)?;
            let mut secret_ref = None;
            if let Some(value) = input.embedded_secret() {
                let reference = SecretManager::generate_ref();
                if let Err(error) = state.secrets.set(&reference, value) {
                    return Err(err(error));
                }
                server.secret_ref = Some(reference.clone());
                secret_ref = Some(reference);
            } else if server.auth_type.requires_secret() {
                return Err(format!(
                    "{} authentication requires a secret",
                    server.auth_type.label()
                ));
            }
            match state.store.save_server(&server) {
                Ok(server) => Ok(ResolvedServer {
                    server,
                    created: true,
                    secret_ref,
                }),
                Err(error) => {
                    if let Some(reference) = &secret_ref {
                        let _ = state.secrets.delete(reference);
                    }
                    Err(err(error))
                }
            }
        }
    }
}

fn cleanup_new_server(state: &AppState, resolved: &ResolvedServer) {
    if resolved.created {
        let _ = state.store.delete_server(&resolved.server.id);
        if let Some(reference) = &resolved.secret_ref {
            let _ = state.secrets.delete(reference);
        }
    }
}

#[tauri::command]
fn list_deployments(state: State<'_, AppState>) -> Result<Vec<DeploymentSummary>, String> {
    state.store.list_deployments().map_err(err)
}

#[tauri::command]
fn get_deployment(state: State<'_, AppState>, id: String) -> Result<DeploymentDetail, String> {
    state.store.deployment_detail(&id).map_err(err)
}

#[tauri::command]
fn save_deployment(
    state: State<'_, AppState>,
    request: DeploymentRequest,
) -> Result<DeploymentSummary, String> {
    if request.deployment.protected && request.deployment.watch {
        return Err("protected deployments cannot be watched; deploy them manually".into());
    }
    request.deployment.validate().map_err(err)?;
    let resolved = resolve_server(&state, &request.server)?;
    let mut summary = match state
        .store
        .save_deployment(&request.deployment, &resolved.server.id)
    {
        Ok(summary) => summary,
        Err(error) => {
            cleanup_new_server(&state, &resolved);
            return Err(err(error));
        }
    };

    if summary.watch {
        let target = state.store.get_target(&summary.id).map_err(err)?;
        let project = state.store.get_project(&target.project_id).map_err(err)?;
        if let Err(error) = state.watch.enable(&target, &project) {
            let _ = state.store.set_watch(&summary.id, false);
            summary.watch = false;
            eprintln!("could not start watching {}: {error}", summary.name);
        }
    } else {
        let _ = state.watch.disable(&summary.id);
    }

    Ok(summary)
}

#[tauri::command]
fn delete_deployment(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let _ = state.watch.disable(&id);
    state.store.delete_deployment(&id).map_err(err)
}

#[tauri::command]
fn preview_sources(
    draft: unki_sling_core::config::deployment::DeploymentDraft,
) -> Result<SourcePreview, String> {
    preview_sources_core(&draft).map_err(err)
}

#[tauri::command]
async fn preview_deployment(state: State<'_, AppState>, id: String) -> Result<DeployPlan, String> {
    let pipeline = Arc::clone(&state.pipeline);
    pipeline.preview(&id, None).await.map_err(err)
}

#[tauri::command]
async fn test_server_draft(
    state: State<'_, AppState>,
    server: DeploymentServerInput,
) -> Result<ServerTestResult, String> {
    let (config, stored_fingerprint) = match &server {
        DeploymentServerInput::Existing { id } => {
            let stored = state.store.get_server(id).map_err(err)?;
            let stored_fingerprint = stored.host_key_fingerprint.clone();
            let (mut config, _) = ssh_config_for_server(&stored, &state.secrets).map_err(err)?;
            config.expected_fingerprint = None;
            (config, stored_fingerprint)
        }
        DeploymentServerInput::New { .. } => {
            let stored = server.to_server().map_err(err)?;
            let secret = server.embedded_secret().map(str::to_owned);
            let auth = match stored.auth_type {
                AuthType::Password => SshAuth::Password(secret.ok_or("password is required")?),
                AuthType::KeyText => SshAuth::KeyText {
                    key: secret.ok_or("private key is required")?,
                    passphrase: None,
                },
                AuthType::KeyFile => {
                    let path = stored
                        .key_path
                        .clone()
                        .filter(|path| !path.trim().is_empty())
                        .ok_or("key file path is required")?;
                    SshAuth::KeyFile {
                        path: expand_path(&path),
                        passphrase: secret,
                    }
                }
                AuthType::Agent => {
                    return Err("SSH agent authentication is not enabled".into());
                }
            };
            let stored_fingerprint = stored.host_key_fingerprint.clone();
            let config = SshConfig::new(
                stored.host.clone(),
                stored.port,
                stored.username.clone(),
                auth,
            )
            .with_fingerprint(stored_fingerprint.clone());
            (config, stored_fingerprint)
        }
    };

    let client = SshClient::connect(&config).await.map_err(err)?;
    let key = client.host_key().clone();
    let prereqs = check_prereqs(&client, &CancellationToken::new())
        .await
        .map_err(err)?;
    let details = prereqs.details.clone();
    let ok = prereqs.ok;
    let trusted = stored_fingerprint.as_deref() == Some(key.fingerprint.as_str());
    let changed = stored_fingerprint.is_some() && !trusted;
    client.disconnect().await.map_err(err)?;
    Ok(ServerTestResult {
        ok,
        algorithm: key.algorithm,
        fingerprint: key.fingerprint,
        trusted,
        changed,
        prereqs,
        details,
    })
}

#[tauri::command]
fn watch_status(state: State<'_, AppState>) -> Result<WatchOverview, String> {
    let targets = state.store.list_targets(None).map_err(err)?;
    let items = targets
        .into_iter()
        .map(|target| WatchStatus {
            watching: target.watch && state.watch.is_watching(&target.id),
            target_id: target.id,
            name: target.name,
        })
        .collect();
    Ok(WatchOverview {
        items,
        paused: state.watch.is_paused(),
    })
}

#[tauri::command]
fn set_watching_paused(state: State<'_, AppState>, paused: bool) -> bool {
    state.watch.set_paused(paused);
    paused
}

#[tauri::command]
fn list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    state.store.list_projects().map_err(err)
}

#[tauri::command]
fn save_project(state: State<'_, AppState>, project: Project) -> Result<Project, String> {
    if project.local_path.trim().is_empty() {
        return Err("local path is required".into());
    }
    state.store.save_project(&project).map_err(err)
}

#[tauri::command]
fn delete_project(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if let Ok(targets) = state.store.list_targets(Some(&id)) {
        for target in targets {
            let _ = state.watch.disable(&target.id);
        }
    }
    state.store.delete_project(&id).map_err(err)
}

#[tauri::command]
fn list_targets(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<Vec<Target>, String> {
    state.store.list_targets(project_id.as_deref()).map_err(err)
}

#[tauri::command]
fn save_target(state: State<'_, AppState>, target: Target) -> Result<Target, String> {
    if target.remote_path.trim().is_empty() {
        return Err("remote path is required".into());
    }
    if target.watch && target.protected {
        return Err("protected targets cannot be watched; deploy them manually".into());
    }
    let saved = state.store.save_target(&target).map_err(err)?;
    if saved.watch {
        let project = state.store.get_project(&saved.project_id).map_err(err)?;
        if let Err(error) = state.watch.enable(&saved, &project) {
            let _ = state.store.set_watch(&saved.id, false);
            return Err(err(error));
        }
    } else {
        let _ = state.watch.disable(&saved.id);
    }
    Ok(saved)
}

#[tauri::command]
fn delete_target(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let _ = state.watch.disable(&id);
    state.store.delete_target(&id).map_err(err)
}

#[tauri::command]
async fn plan_deploy(
    state: State<'_, AppState>,
    target_id: String,
    git_ref: Option<String>,
) -> Result<DeployPlan, String> {
    let pipeline = Arc::clone(&state.pipeline);
    pipeline
        .preview(&target_id, git_ref.as_deref())
        .await
        .map_err(err)
}

#[tauri::command]
async fn start_deploy(
    app: AppHandle,
    state: State<'_, AppState>,
    target_id: String,
    mode: String,
    force: bool,
    allow_protected: bool,
) -> Result<String, String> {
    let mode = RunMode::from_str(&mode).map_err(err)?;
    preflight(&state, &target_id, mode, allow_protected)?;
    let pipeline = Arc::clone(&state.pipeline);
    let run_id = uuid::Uuid::new_v4().to_string();
    let task_id = run_id.clone();
    tauri::async_runtime::spawn(async move {
        let options = RunOptions {
            mode,
            force,
            git_ref: None,
            allow_protected,
        };
        if let Err(error) = pipeline
            .run_with_id(&task_id, &target_id, options, CancellationToken::new())
            .await
        {
            eprintln!("deploy run failed: {error}");
            let _ = app.emit(
                "deploy:state",
                serde_json::json!({
                    "run_id": task_id,
                    "status": "failed",
                    "summary": { "message": error.to_string() },
                }),
            );
        }
    });
    Ok(run_id)
}

#[tauri::command]
async fn deploy_revision(
    app: AppHandle,
    state: State<'_, AppState>,
    target_id: String,
    sha: String,
    allow_protected: bool,
) -> Result<String, String> {
    preflight(&state, &target_id, RunMode::Apply, allow_protected)?;
    let pipeline = Arc::clone(&state.pipeline);
    let run_id = uuid::Uuid::new_v4().to_string();
    let task_id = run_id.clone();
    tauri::async_runtime::spawn(async move {
        let options = RunOptions {
            mode: RunMode::Apply,
            force: false,
            git_ref: Some(sha),
            allow_protected,
        };
        if let Err(error) = pipeline
            .run_with_id(&task_id, &target_id, options, CancellationToken::new())
            .await
        {
            eprintln!("revision deploy failed: {error}");
            let _ = app.emit(
                "deploy:state",
                serde_json::json!({
                    "run_id": task_id,
                    "status": "failed",
                    "summary": { "message": error.to_string() },
                }),
            );
        }
    });
    Ok(run_id)
}

#[tauri::command]
fn cancel_run(state: State<'_, AppState>, run_id: String) -> bool {
    state.pipeline.jobs().cancel(&run_id)
}

#[tauri::command]
async fn verify_target(
    app: AppHandle,
    state: State<'_, AppState>,
    target_id: String,
) -> Result<String, String> {
    preflight(&state, &target_id, RunMode::Verify, false)?;
    let pipeline = Arc::clone(&state.pipeline);
    let run_id = uuid::Uuid::new_v4().to_string();
    let task_id = run_id.clone();
    tauri::async_runtime::spawn(async move {
        let options = RunOptions {
            mode: RunMode::Verify,
            ..RunOptions::default()
        };
        if let Err(error) = pipeline
            .run_with_id(&task_id, &target_id, options, CancellationToken::new())
            .await
        {
            eprintln!("verify run failed: {error}");
            let _ = app.emit(
                "deploy:state",
                serde_json::json!({
                    "run_id": task_id,
                    "status": "failed",
                    "summary": { "message": error.to_string() },
                }),
            );
        }
    });
    Ok(run_id)
}

#[tauri::command]
async fn reset_deployment(
    state: State<'_, AppState>,
    target_id: String,
    purge_remote: bool,
) -> Result<ResetOutcome, String> {
    if state.pipeline.jobs().is_target_busy(&target_id) {
        return Err("deployment already has an active run".into());
    }
    let pipeline = Arc::clone(&state.pipeline);
    pipeline
        .reset_manifest(&target_id, purge_remote, CancellationToken::new())
        .await
        .map_err(err)
}

#[tauri::command]
fn list_runs(
    state: State<'_, AppState>,
    target_id: Option<String>,
    page: u32,
) -> Result<Vec<Run>, String> {
    state
        .store
        .list_runs(target_id.as_deref(), 50, page.saturating_mul(50))
        .map_err(err)
}

#[tauri::command]
fn get_run(state: State<'_, AppState>, run_id: String) -> Result<RunDetail, String> {
    let run = state.store.get_run(&run_id).map_err(err)?;
    let log_tail = run
        .log_path
        .as_deref()
        .map(read_log_tail)
        .unwrap_or_default();
    Ok(RunDetail { run, log_tail })
}

#[tauri::command]
fn list_revisions(state: State<'_, AppState>, target_id: String) -> Result<Vec<Revision>, String> {
    state.pipeline.revisions(&target_id).map_err(err)
}

#[tauri::command]
fn set_watch(state: State<'_, AppState>, target_id: String, enabled: bool) -> Result<(), String> {
    if enabled {
        let target = state.store.get_target(&target_id).map_err(err)?;
        if target.protected {
            return Err("protected targets cannot be watched; deploy them manually".into());
        }
        let project = state.store.get_project(&target.project_id).map_err(err)?;
        state.watch.enable(&target, &project).map_err(err)?;
    } else {
        state.watch.disable(&target_id).map_err(err)?;
    }
    state.store.set_watch(&target_id, enabled).map_err(err)
}

#[tauri::command]
fn get_watch_status(state: State<'_, AppState>) -> Result<Vec<WatchStatus>, String> {
    let targets = state.store.list_targets(None).map_err(err)?;
    Ok(targets
        .into_iter()
        .map(|target| WatchStatus {
            watching: target.watch && state.watch.is_watching(&target.id),
            target_id: target.id,
            name: target.name,
        })
        .collect())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.store.load_settings().map_err(err)
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state.store.save_settings(&settings).map_err(err)?;
    use tauri_plugin_autostart::ManagerExt as _;
    let manager = app.autolaunch();
    let result = if settings.autostart {
        manager.enable()
    } else {
        manager.disable()
    };
    if let Err(error) = result {
        eprintln!("autostart update failed: {error}");
    }
    Ok(settings)
}

#[tauri::command]
fn get_paths(state: State<'_, AppState>) -> PathsInfo {
    PathsInfo {
        config_dir: state.paths.config_dir().display().to_string(),
        data_dir: state.paths.data_dir().display().to_string(),
        logs_dir: state.paths.logs_dir().display().to_string(),
        database: state.paths.database_path().display().to_string(),
    }
}

#[tauri::command]
fn open_logs_dir(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.paths.logs_dir();
    std::fs::create_dir_all(&dir).map_err(err)?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(err)
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.watch.shutdown();
    }
    app.exit(0);
}

fn read_log_tail(path: &str) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() > 400 {
        lines = lines.split_off(lines.len() - 400);
    }
    lines.join("\n")
}

fn show_main(app: &AppHandle) {
    // Unhide the whole app so Cmd+H can be undone as well as window hiding.
    #[cfg(target_os = "macos")]
    let _ = app.show();
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn build_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Unki Sling", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause watching", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &pause, &quit])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Unki Sling")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "pause" => {
                if let Some(state) = app.try_state::<AppState>() {
                    let paused = state.watch.toggle_paused();
                    let _ = app.emit("watch:paused", paused);
                }
            }
            "quit" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.watch.shutdown();
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    // Menu bar items take a template image: black plus alpha, recoloured by the
    // system for the light and dark menu bar.
    #[cfg(target_os = "macos")]
    {
        if let Ok(template) =
            tauri::image::Image::from_bytes(include_bytes!("../icons/tray-template.png"))
        {
            builder = builder.icon(template).icon_as_template(true);
        }
    }

    // Panels and the Windows notification area show a small icon; the full-size
    // window icon turns to mush when scaled down to 16–24 px.
    #[cfg(not(target_os = "macos"))]
    if let Ok(icon) = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png")) {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

/// Finder launches an app with a minimal `PATH`, so a `git` installed by
/// Homebrew is invisible unless its directory is added back.
#[cfg(target_os = "macos")]
fn augment_path() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
        if !dirs.iter().any(|dir| dir == Path::new(extra)) {
            dirs.push(PathBuf::from(extra));
        }
    }
    if let Ok(joined) = std::env::join_paths(dirs) {
        // SAFETY: runs once at startup before any other thread touches the
        // environment.
        unsafe { std::env::set_var("PATH", joined) };
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    augment_path();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let paths = AppPaths::discover()?;
            paths.ensure()?;
            let log_guard = init_logging(&paths.logs_dir());
            tracing::info!("Unki Sling {} starting", unki_sling_core::VERSION);
            let store = Store::open(paths.database_path())?;

            let secrets = Arc::new(SecretManager::with_default_service(paths.config_dir()));
            if paths.secrets_path().exists()
                && let Ok(passphrase) = std::env::var("UNKI_SLING_VAULT_PASSPHRASE")
            {
                let _ = secrets.unlock_vault(&passphrase);
            }

            if let Ok(settings) = store.load_settings() {
                let _ = store.prune_runs(settings.log_retention_days);
            }
            if let Ok(cancelled) = store.cancel_interrupted_runs()
                && cancelled > 0
            {
                tracing::warn!("marked {cancelled} interrupted run(s) as cancelled");
            }

            let sink: Arc<dyn EventSink> = Arc::new(TauriSink {
                app: app.handle().clone(),
            });
            let pipeline = Arc::new(Pipeline::new(
                store.clone(),
                Arc::clone(&secrets),
                sink,
                paths.run_logs_dir(),
            ));

            let watch = Arc::new(WatchService::new(Arc::new(AppWatchTrigger {
                app: app.handle().clone(),
            }))?);
            let startup_targets = store.list_targets(None).unwrap_or_default();

            app.manage(AppState {
                store,
                secrets,
                pipeline,
                watch: Arc::clone(&watch),
                paths,
                _log_guard: log_guard,
            });

            for target in startup_targets {
                if target.watch
                    && !target.protected
                    && let Ok(project) = app
                        .state::<AppState>()
                        .store
                        .get_project(&target.project_id)
                {
                    let _ = watch.enable(&target, &project);
                }
            }

            // Tray creation loads AppIndicator at runtime on Linux; a missing
            // library must not take down the whole app.
            let tray_available = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                build_tray(app)
            })) {
                Ok(Ok(())) => true,
                Ok(Err(error)) => {
                    tracing::warn!("tray icon unavailable: {error}");
                    false
                }
                Err(_) => {
                    tracing::warn!(
                        "tray icon unavailable: install libayatana-appindicator \
                         (Arch) or libayatana-appindicator3-1 (Debian/Ubuntu)"
                    );
                    false
                }
            };
            app.manage(TrayAvailable(tray_available));
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            api.prevent_close();

            let app = window.app_handle();
            let tray_available = app
                .try_state::<TrayAvailable>()
                .map(|tray| tray.0)
                .unwrap_or(false);

            // macOS keeps an app alive when its last window closes; the Dock
            // icon brings the window back through RunEvent::Reopen.
            if cfg!(target_os = "macos") {
                if tray_available {
                    let _ = window.hide();
                } else {
                    let _ = app.emit("app:confirm-quit", ());
                }
                return;
            }

            let state = app.state::<AppState>();
            let watching = state
                .store
                .list_targets(None)
                .map(|targets| targets.into_iter().any(|target| target.watch))
                .unwrap_or(false);
            if watching && tray_available {
                let _ = window.hide();
            } else {
                let _ = app.emit("app:confirm-quit", ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_servers,
            save_server,
            delete_server,
            test_server,
            test_server_draft,
            trust_host_key,
            list_deployments,
            get_deployment,
            save_deployment,
            delete_deployment,
            preview_sources,
            preview_deployment,
            watch_status,
            set_watching_paused,
            list_projects,
            save_project,
            delete_project,
            list_targets,
            save_target,
            delete_target,
            plan_deploy,
            start_deploy,
            deploy_revision,
            cancel_run,
            verify_target,
            reset_deployment,
            list_runs,
            get_run,
            list_revisions,
            set_watch,
            get_watch_status,
            get_settings,
            save_settings,
            get_paths,
            open_logs_dir,
            vault_status,
            unlock_vault,
            quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Unki Sling");

    app.run(|app, event| match event {
        // Dock click, or a second launch, while the window is hidden.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => show_main(app),
        // Cmd+Q and the tray quit path never reach CloseRequested.
        tauri::RunEvent::Exit => {
            if let Some(state) = app.try_state::<AppState>() {
                state.watch.shutdown();
            }
        }
        _ => {}
    });
}
