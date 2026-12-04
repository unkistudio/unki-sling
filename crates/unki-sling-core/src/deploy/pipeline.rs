//! The deploy pipeline: plan, stage, upload, guard, check, apply, record.

use std::fmt::Write as _;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::check;
use crate::config::models::{
    ManifestEntry, Project, Run, RunMode, RunStatus, RunSummary, Server, SourceMode, Target,
};
use crate::config::store::Store;
use crate::deploy::archive::build_archive;
use crate::deploy::drift::{self, DriftReport};
use crate::deploy::paths::{validate_remote_rel, validate_remote_root};
use crate::deploy::plan::DeployPlan;
use crate::deploy::revisions::{list_revisions, materialize_revision};
use crate::deploy::script::{ApplyScript, build_apply_script, permission_plan};
use crate::deploy::stage::{StagedTree, stage};
use crate::error::{Error, Result};
use crate::health::{self, HealthReport};
use crate::jobs::JobManager;
use crate::secret::{SecretManager, redact_secrets, redact_sensitive};
use crate::source::{SourceSet, plan_sources_from};
use crate::ssh::{
    CommandOutput, HostKeyInfo, PrereqReport, SshAuth, SshClient, SshConfig, check_prereqs,
    shell_quote,
};

/// Stream tag for log events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogStream {
    Stdout,
    Stderr,
    Info,
}

/// Receives log lines and state transitions from the pipeline.
pub trait EventSink: Send + Sync {
    fn log(&self, run_id: &str, stream: LogStream, line: &str);
    fn state(&self, run_id: &str, status: RunStatus, summary: &RunSummary);
    /// Called when the server presents a host key that is not yet trusted.
    fn host_key(&self, _server_id: &str, _host: &str, _info: &HostKeyInfo) {}
}

/// Sink used by tests and by callers that do not want events.
pub struct NoopSink;

impl EventSink for NoopSink {
    fn log(&self, _run_id: &str, _stream: LogStream, _line: &str) {}
    fn state(&self, _run_id: &str, _status: RunStatus, _summary: &RunSummary) {}
}

/// Options for a pipeline run.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub mode: RunMode,
    pub force: bool,
    pub git_ref: Option<String>,
    /// Required to apply to a protected target.
    pub allow_protected: bool,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            mode: RunMode::Apply,
            force: false,
            git_ref: None,
            allow_protected: false,
        }
    }
}

/// What a manifest reset did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResetOutcome {
    /// Files the manifest tracked before the reset.
    pub tracked: usize,
    /// Files removed from the server (only when purging).
    pub removed: usize,
    pub purged: bool,
}

/// Everything produced by a run.
#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub run: Run,
    pub plan: DeployPlan,
    pub drift: Option<DriftReport>,
    pub health: Option<HealthReport>,
    pub prereqs: Option<PrereqReport>,
}

#[derive(Default)]
struct Execution {
    plan: Option<DeployPlan>,
    drift: Option<DriftReport>,
    health: Option<HealthReport>,
    prereqs: Option<PrereqReport>,
    applied: bool,
}

/// Orchestrates deploys for one application instance.
pub struct Pipeline {
    store: Store,
    secrets: Arc<SecretManager>,
    sink: Arc<dyn EventSink>,
    jobs: JobManager,
    logs_dir: PathBuf,
}

impl Pipeline {
    pub fn new(
        store: Store,
        secrets: Arc<SecretManager>,
        sink: Arc<dyn EventSink>,
        logs_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            store,
            secrets,
            sink,
            jobs: JobManager::new(),
            logs_dir: logs_dir.into(),
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn jobs(&self) -> &JobManager {
        &self.jobs
    }

    /// Stage and diff without creating a run or touching a server.
    pub async fn preview(&self, target_id: &str, git_ref: Option<&str>) -> Result<DeployPlan> {
        let target = self.store.get_target(target_id)?;
        let project = self.store.get_project(&target.project_id)?;
        let server = self.store.get_server(&target.server_id)?;
        let (staged, mut plan) = self.prepare(&target, &project, git_ref)?;
        plan.warnings
            .extend(permission_plan(&target, &server)?.warnings);
        drop(staged);
        Ok(plan)
    }

    /// List revisions available for rollback.
    pub fn revisions(&self, target_id: &str) -> Result<Vec<crate::config::models::Revision>> {
        let target = self.store.get_target(target_id)?;
        let project = self.store.get_project(&target.project_id)?;
        list_revisions(&project, 50)
    }

    /// Forget the deploy manifest and optionally delete the files it tracks.
    ///
    /// With `purge_remote`, only manifest-listed paths inside the target's
    /// `remote_path` are removed; the root itself is never touched. Snapshots
    /// follow the app settings, so a purge can be recovered.
    pub async fn reset_manifest(
        &self,
        target_id: &str,
        purge_remote: bool,
        cancel: CancellationToken,
    ) -> Result<ResetOutcome> {
        let target = self.store.get_target(target_id)?;
        let server = self.store.get_server(&target.server_id)?;
        validate_remote_root(&target.remote_path)?;

        let manifest = self.store.manifest(target_id)?;
        let mut outcome = ResetOutcome {
            tracked: manifest.len(),
            removed: 0,
            purged: purge_remote,
        };

        if purge_remote && !manifest.is_empty() {
            if server.host_key_fingerprint.is_none() {
                return Err(Error::HostKey(format!(
                    "host key for {} is not trusted yet; use Test connection and trust the fingerprint first",
                    server.host
                )));
            }
            let (config, _secrets) = ssh_config_for_server(&server, &self.secrets)?;
            let client = SshClient::connect(&config).await?;
            let settings = self.store.load_settings()?;
            let snapshot = self.snapshot_path(&settings);
            let sudo = permission_plan(&target, &server)?.sudo;
            let script = build_reset_script(
                &target.remote_path,
                &manifest,
                snapshot.as_deref(),
                sudo.as_deref(),
            )?;

            let output = client
                .exec_with_stdin("sh -s", script.as_bytes(), &cancel)
                .await;
            let output = match output {
                Ok(output) => output,
                Err(error) => {
                    let _ = client.disconnect().await;
                    return Err(error);
                }
            };
            if !output.stdout.is_empty() {
                tracing::info!("manifest reset: {}", output.stdout.trim());
            }
            if !output.success() {
                let _ = client.disconnect().await;
                return Err(remote_error("reset script failed", &output));
            }
            outcome.removed = manifest.len();
            let _ = client.disconnect().await;
        }

        self.store.clear_manifest(target_id)?;
        Ok(outcome)
    }

    /// Verify the server against the stored manifest.
    pub async fn verify(
        &self,
        target_id: &str,
        cancel: CancellationToken,
    ) -> Result<(DriftReport, Run)> {
        let outcome = self
            .run(
                target_id,
                RunOptions {
                    mode: RunMode::Verify,
                    ..RunOptions::default()
                },
                cancel,
            )
            .await?;
        let report = outcome
            .drift
            .clone()
            .ok_or_else(|| Error::Other("verify did not produce a report".into()))?;
        Ok((report, outcome.run))
    }

    /// Deploy a specific git revision.
    pub async fn deploy_revision(
        &self,
        target_id: &str,
        sha: &str,
        force: bool,
        allow_protected: bool,
        cancel: CancellationToken,
    ) -> Result<RunOutcome> {
        self.run(
            target_id,
            RunOptions {
                mode: RunMode::Apply,
                force,
                git_ref: Some(sha.to_owned()),
                allow_protected,
            },
            cancel,
        )
        .await
    }

    /// Execute a run with an automatically generated identifier.
    pub async fn run(
        &self,
        target_id: &str,
        options: RunOptions,
        cancel: CancellationToken,
    ) -> Result<RunOutcome> {
        let run_id = uuid::Uuid::new_v4().to_string();
        self.run_with_id(&run_id, target_id, options, cancel).await
    }

    /// Execute a run with a caller-supplied identifier.
    ///
    /// The desktop app uses this so it can return the id to the UI before the
    /// long-running work finishes.
    pub async fn run_with_id(
        &self,
        run_id: &str,
        target_id: &str,
        options: RunOptions,
        cancel: CancellationToken,
    ) -> Result<RunOutcome> {
        let target = self.store.get_target(target_id)?;
        let project = self.store.get_project(&target.project_id)?;
        let server = self.store.get_server(&target.server_id)?;

        validate_remote_root(&target.remote_path)?;

        let settings = self.store.load_settings()?;
        let limit = settings.max_concurrent_runs.max(1) as usize;
        let mut same_server = 0usize;
        for (_, active_target) in self.jobs.active_runs() {
            if let Ok(active) = self.store.get_target(&active_target)
                && active.server_id == server.id
            {
                same_server += 1;
            }
        }
        if same_server >= limit {
            return Err(Error::InvalidInput(format!(
                "server {} already has {same_server} active run(s); concurrency limit is {limit}",
                server.name
            )));
        }

        if target.protected && options.mode == RunMode::Apply && !options.allow_protected {
            return Err(Error::InvalidInput(format!(
                "target {} is protected; confirm the deploy in the app",
                target.name
            )));
        }
        if self.jobs.is_target_busy(target_id) {
            return Err(Error::InvalidInput(format!(
                "target {} already has an active run",
                target.name
            )));
        }

        let needs_ssh = options.mode != RunMode::Dry;
        if needs_ssh && server.host_key_fingerprint.is_none() {
            return Err(Error::HostKey(format!(
                "host key for {} is not trusted yet; use Test connection and trust the fingerprint first",
                server.host
            )));
        }

        let (ssh_config, secret_values) = if needs_ssh {
            let (config, values) = ssh_config_for_server(&server, &self.secrets)?;
            (Some(config), values)
        } else {
            (None, Vec::new())
        };

        let run_id = run_id.to_owned();
        let log_path = self.logs_dir.join(format!("{run_id}.log"));
        let kind = options.mode.kind();
        let mut run = Run {
            id: run_id.clone(),
            target_id: target.id.clone(),
            kind,
            mode: options.mode,
            git_ref: options.git_ref.clone(),
            started_at: now(),
            finished_at: None,
            status: RunStatus::Running,
            added: 0,
            changed: 0,
            deleted: 0,
            pruned: 0,
            bytes: 0,
            log_path: Some(log_path.to_string_lossy().into_owned()),
        };
        self.store.insert_run(&run)?;
        self.jobs.register(&run_id, target_id, cancel.clone())?;

        let logger = RunLogger::new(&run_id, log_path, Arc::clone(&self.sink), secret_values);
        self.sink.state(
            &run_id,
            RunStatus::Running,
            &RunSummary {
                message: format!("starting {} for {}", options.mode.as_str(), target.name),
                ..RunSummary::default()
            },
        );

        let logger = Arc::new(logger);
        let mut execution = Execution::default();
        let result = if options.mode == RunMode::Verify {
            self.verify_impl(
                &target,
                ssh_config.as_ref(),
                &logger,
                &cancel,
                &mut execution,
            )
            .await
        } else {
            self.apply_impl(
                &target,
                &project,
                &server,
                ssh_config.as_ref(),
                &options,
                &logger,
                &cancel,
                &mut execution,
            )
            .await
        };

        let (status, message) = match &result {
            Ok(()) => {
                if let Some(drift) = execution.drift.as_ref() {
                    let status = if drift.ok {
                        RunStatus::Ok
                    } else {
                        RunStatus::Failed
                    };
                    (status, drift.summary())
                } else if let Some(health) = execution.health.as_ref().filter(|report| !report.ok) {
                    (RunStatus::Failed, health.summary())
                } else if let Some(plan) = execution.plan.as_ref() {
                    (RunStatus::Ok, plan.summary())
                } else {
                    (RunStatus::Ok, "completed".into())
                }
            }
            Err(error) if error.is_cancelled() => (RunStatus::Cancelled, "cancelled".into()),
            Err(error) => (RunStatus::Failed, error.to_string()),
        };

        if let Err(error) = &result {
            logger.error(&error.to_string());
        }
        logger.info(&format!("run finished: {status:?} - {message}"));

        if let Some(plan) = &execution.plan {
            run.added = plan.added.len() as i64;
            run.changed = plan.changed.len() as i64;
            run.deleted = plan.deleted.len() as i64;
            run.bytes = plan.total_bytes as i64;
            if execution.applied {
                run.pruned = plan.deleted.len() as i64;
            }
        }
        run.finished_at = Some(now());
        run.status = status;
        run.log_path = Some(logger.path().to_string_lossy().into_owned());

        if let Err(error) = self.store.update_run(&run) {
            logger.error(&format!("could not record run: {error}"));
        }
        let summary = RunSummary {
            added: run.added,
            changed: run.changed,
            deleted: run.deleted,
            pruned: run.pruned,
            bytes: run.bytes,
            message,
        };
        self.sink.state(&run.id, status, &summary);
        self.jobs.finish(&run.id);

        result?;

        Ok(RunOutcome {
            plan: execution.plan.unwrap_or_default(),
            drift: execution.drift,
            health: execution.health,
            prereqs: execution.prereqs,
            run,
        })
    }

    fn prepare(
        &self,
        target: &Target,
        project: &Project,
        git_ref: Option<&str>,
    ) -> Result<(StagedTree, DeployPlan)> {
        let mut revision_guard = None;
        let (root, mode) = match git_ref {
            Some(sha) => {
                let dir = materialize_revision(project, sha)?;
                revision_guard = Some(dir);
                let root = revision_guard
                    .as_ref()
                    .expect("revision directory was created")
                    .path()
                    .to_path_buf();
                (root, Some(SourceMode::Files))
            }
            None => (project.root(), None),
        };

        let sources: SourceSet = plan_sources_from(project, &root, mode)?;
        let staged = stage(&sources.files, project.newline)?;
        let manifest = self.store.manifest(&target.id)?;
        let mut plan = DeployPlan::from_staged(&staged, &manifest);
        plan.warnings.extend(sources.warnings.clone());
        drop(revision_guard);
        Ok((staged, plan))
    }

    async fn verify_impl(
        &self,
        target: &Target,
        ssh_config: Option<&SshConfig>,
        logger: &RunLogger,
        cancel: &CancellationToken,
        execution: &mut Execution,
    ) -> Result<()> {
        let config = ssh_config.ok_or_else(|| Error::Ssh("missing SSH configuration".into()))?;
        logger.info(&format!("connecting to {}:{}", config.host, config.port));
        let client = SshClient::connect(config).await?;
        logger.host_key(client.host_key());

        let manifest = self.store.manifest(&target.id)?;
        logger.info(&format!("verifying {} manifest entries", manifest.len()));
        let report = drift::verify(&client, &target.remote_path, &manifest, cancel).await?;
        logger.info(&report.summary());
        for path in &report.missing {
            logger.warn(&format!("missing on server: {path}"));
        }
        for item in &report.modified {
            logger.warn(&format!(
                "modified on server: {} (manifest {}, remote {})",
                item.path,
                item.expected.as_deref().unwrap_or("?"),
                item.actual.as_deref().unwrap_or("?")
            ));
        }
        let _ = client.disconnect().await;
        execution.drift = Some(report);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn apply_impl(
        &self,
        target: &Target,
        project: &Project,
        server: &Server,
        ssh_config: Option<&SshConfig>,
        options: &RunOptions,
        logger: &RunLogger,
        cancel: &CancellationToken,
        execution: &mut Execution,
    ) -> Result<()> {
        let started = std::time::Instant::now();
        let (staged, mut plan) = self.prepare(target, project, options.git_ref.as_deref())?;
        plan.warnings
            .extend(permission_plan(target, server)?.warnings);
        logger.info(&format!("plan: {}", plan.summary()));
        for change in plan.added.iter().take(20) {
            logger.info(&format!("added: {}", change.rel_path));
        }
        for change in plan.changed.iter().take(20) {
            logger.info(&format!("changed: {}", change.rel_path));
        }
        for path in plan.deleted.iter().take(20) {
            logger.info(&format!("deleted: {path}"));
        }
        for warning in &plan.warnings {
            logger.warn(warning);
        }
        execution.plan = Some(plan.clone());

        if options.mode == RunMode::Dry {
            logger.info(&format!(
                "dry run completed in {} ms; nothing was uploaded",
                started.elapsed().as_millis()
            ));
            return Ok(());
        }

        let config = ssh_config.ok_or_else(|| Error::Ssh("missing SSH configuration".into()))?;
        logger.info(&format!("connecting to {}:{}", config.host, config.port));
        let client = SshClient::connect(config).await?;
        logger.host_key(client.host_key());

        let prereqs = check_prereqs(&client, cancel).await?;
        logger.info(&format!("remote prerequisites: {}", prereqs.details));
        if !prereqs.ok {
            return Err(Error::Deploy(format!(
                "server is missing required tools: {}",
                prereqs.missing.join(", ")
            )));
        }
        execution.prereqs = Some(prereqs);

        if plan.is_empty() {
            logger.info("nothing to deploy; server already matches the manifest");
            let _ = client.disconnect().await;
            return Ok(());
        }

        let settings = self.store.load_settings()?;
        validate_remote_root(&settings.remote_stage_base)?;
        let base = settings.remote_stage_base.trim_end_matches('/');
        let archive = build_archive(&staged, &plan.uploads())?;
        let permissions = permission_plan(target, server)?;
        let snapshot = self.snapshot_path(&settings);

        let stage_command = format!("mktemp -d {}/unki-sling.XXXXXX", shell_quote(base));
        let stage_output = run_checked(&client, &stage_command, cancel).await?;
        let stage_path = stage_output.stdout.trim().to_owned();
        validate_remote_root(&stage_path)?;
        if !stage_path.starts_with(base) {
            return Err(Error::Deploy(format!(
                "server returned an unexpected staging path: {stage_path}"
            )));
        }
        logger.info(&format!("remote staging directory: {stage_path}"));

        logger.info(&format!(
            "uploading {} file(s), {} bytes",
            plan.uploads().len(),
            plan.total_bytes
        ));
        // Send tar's own output to a file instead of the SSH channel. While the
        // archive is streaming we are not reading the channel, so a chatty tar
        // (warnings, one line per file) can fill the remote window, which stops
        // the server from draining stdin and deadlocks the upload.
        let extract_log = format!("{stage_path}/.extract.log");
        let extract = format!(
            "tar -xzf - -C {stage} >{log} 2>&1; rc=$?; if [ \"$rc\" -ne 0 ]; then tail -n 40 {log} >&2; fi; exit $rc",
            stage = shell_quote(&stage_path),
            log = shell_quote(&extract_log),
        );
        let archive_file =
            std::fs::File::open(archive.path()).map_err(|e| Error::io(archive.path(), e))?;
        let mut reported = 0u64;
        let output = client
            .exec_with_reader_progress(&extract, archive_file, cancel, |sent| {
                if sent.saturating_sub(reported) >= UPLOAD_PROGRESS_STEP {
                    reported = sent;
                    logger.info(&format!("uploaded {sent} of {} bytes", plan.total_bytes));
                }
            })
            .await;
        let output = match output {
            Ok(output) if output.success() => output,
            Ok(output) => {
                cleanup_stage(&client, &stage_path).await;
                return Err(remote_error("tar extraction failed", &output));
            }
            Err(error) => {
                cleanup_stage(&client, &stage_path).await;
                return Err(error);
            }
        };
        drop(output);
        logger.info(&format!("upload complete: {} bytes", plan.total_bytes));

        let apply_result: Result<CommandOutput> = async {
            let guard = drift::check_drift(
                &client,
                &target.remote_path,
                &plan,
                &self.store.manifest(&target.id)?,
                options.force,
                cancel,
            )
            .await?;
            for warning in &guard.warnings {
                logger.warn(warning);
                plan.warnings.push(warning.clone());
            }
            if !guard.drifted.is_empty() {
                logger.warn(&format!(
                    "forced overwrite of {} drifted file(s)",
                    guard.drifted.len()
                ));
            }

            self.run_checks(&client, target, &stage_path, logger, cancel)
                .await?;

            let uploads: Vec<crate::deploy::plan::PlannedChange> =
                plan.uploads().into_iter().cloned().collect();
            let script = build_apply_script(&ApplyScript {
                remote_root: &target.remote_path,
                stage: &stage_path,
                files: &uploads,
                pruned: &plan.deleted,
                permissions: &permissions,
                post_commands: &target.post_commands,
                snapshot: snapshot.as_deref(),
            })?;

            logger.info("applying staged files");
            client
                .exec_with_stdin("sh -s", script.as_bytes(), cancel)
                .await
        }
        .await;

        let output = match apply_result {
            Ok(output) => output,
            Err(error) => {
                cleanup_stage(&client, &stage_path).await;
                return Err(error);
            }
        };
        if !output.stdout.is_empty() {
            logger.stdout(&output.stdout);
        }
        if !output.stderr.is_empty() {
            logger.stderr(&output.stderr);
        }
        cleanup_stage(&client, &stage_path).await;
        if !output.success() {
            return Err(remote_error("apply script failed", &output));
        }
        execution.applied = true;

        if let Some(path) = &snapshot {
            logger.info(&format!("snapshot written to {path}"));
            self.prune_snapshots(&client, &settings, logger, cancel)
                .await;
        }

        let deployed_at = now();
        let upserts: Vec<ManifestEntry> = plan
            .added
            .iter()
            .chain(plan.changed.iter())
            .map(|change| ManifestEntry {
                target_id: target.id.clone(),
                path: change.rel_path.clone(),
                sha256: change.sha256.clone(),
                size: change.size as i64,
                executable: change.executable,
                deployed_at: deployed_at.clone(),
            })
            .collect();
        self.store
            .commit_manifest(&target.id, &upserts, &plan.deleted)?;
        logger.info(&format!(
            "manifest updated: {} upserted, {} pruned",
            upserts.len(),
            plan.deleted.len()
        ));

        if let Some(spec) = &target.health {
            let report = health::run(Some(&client), spec, &target.remote_path, cancel).await?;
            logger.info(&report.summary());
            for check in report.failures() {
                logger.warn(&format!(
                    "health check {} failed: {}",
                    check.name, check.detail
                ));
            }
            execution.health = Some(report);
        }

        let _ = client.disconnect().await;
        logger.info(&format!(
            "apply completed in {} ms",
            started.elapsed().as_millis()
        ));
        Ok(())
    }

    async fn run_checks(
        &self,
        client: &SshClient,
        target: &Target,
        stage_path: &str,
        logger: &RunLogger,
        cancel: &CancellationToken,
    ) -> Result<()> {
        for check in target.checks.iter().filter(|check| check.enabled) {
            if check.command.trim().is_empty() {
                continue;
            }
            let name = if check.name.is_empty() {
                "check"
            } else {
                &check.name
            };
            logger.info(&format!("running check: {name}"));
            let rendered = check::render(&check.command, stage_path);
            let command = format!(
                "cd {} && sh -lc {}",
                shell_quote(stage_path),
                shell_quote(&rendered)
            );
            let output = client.exec(&command, cancel).await?;
            if !output.stdout.is_empty() {
                logger.stdout(&output.stdout);
            }
            if !output.stderr.is_empty() {
                logger.stderr(&output.stderr);
            }
            if !output.success() {
                return Err(Error::CheckFailed(format!(
                    "{name} failed with exit {}",
                    output.status
                )));
            }
            logger.info(&format!("check passed: {name}"));
        }
        Ok(())
    }

    fn snapshot_path(&self, settings: &crate::config::models::AppSettings) -> Option<String> {
        if !settings.snapshots_enabled {
            return None;
        }
        let base = if settings.snapshot_path.trim().is_empty() {
            format!(
                "{}/unki-sling-snapshots",
                settings.remote_stage_base.trim_end_matches('/')
            )
        } else {
            settings.snapshot_path.trim_end_matches('/').to_owned()
        };
        if validate_remote_root(&base).is_err() {
            return None;
        }
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        Some(format!("{base}/unki-sling-snapshot-{stamp}.tar.gz"))
    }

    async fn prune_snapshots(
        &self,
        client: &SshClient,
        settings: &crate::config::models::AppSettings,
        logger: &RunLogger,
        cancel: &CancellationToken,
    ) {
        let base = if settings.snapshot_path.trim().is_empty() {
            format!(
                "{}/unki-sling-snapshots",
                settings.remote_stage_base.trim_end_matches('/')
            )
        } else {
            settings.snapshot_path.trim_end_matches('/').to_owned()
        };
        let keep = settings.snapshot_retention.max(1);
        let command = format!(
            "ls -1t {}/unki-sling-snapshot-*.tar.gz 2>/dev/null | tail -n +{} | xargs rm -f 2>/dev/null || true",
            shell_quote(&base),
            keep + 1
        );
        if let Ok(output) = client.exec(&command, cancel).await
            && !output.stderr.is_empty()
        {
            logger.warn(output.stderr.trim());
        }
    }
}

async fn run_checked(
    client: &SshClient,
    command: &str,
    cancel: &CancellationToken,
) -> Result<CommandOutput> {
    let output = client.exec(command, cancel).await?;
    if !output.success() {
        return Err(remote_error("remote command failed", &output));
    }
    Ok(output)
}

fn remote_error(context: &str, output: &CommandOutput) -> Error {
    let detail = if !output.stderr.trim().is_empty() {
        output.stderr.trim()
    } else {
        output.stdout.trim()
    };
    Error::Deploy(format!(
        "{context} (exit {}): {}",
        output.status,
        truncate(detail, 1000)
    ))
}

/// Remove the manifest's files inside the deploy root, then prune empty dirs.
fn build_reset_script(
    remote_root: &str,
    manifest: &[ManifestEntry],
    snapshot: Option<&str>,
    sudo: Option<&str>,
) -> Result<String> {
    validate_remote_root(remote_root)?;
    if let Some(path) = snapshot {
        validate_remote_root(path)?;
    }

    let mut script = String::with_capacity(512 + manifest.len() * 80);
    script.push_str("#!/bin/sh\nset -eu\n\n");
    let _ = writeln!(script, "DEST={}", shell_quote(remote_root));
    let _ = writeln!(script, "SNAPSHOT={}", shell_quote(snapshot.unwrap_or("")));
    let _ = writeln!(script, "SUDO={}", shell_quote(sudo.unwrap_or("")));
    script.push_str(
        "if [ ! -d \"$DEST\" ]; then\n  echo \"remote path is missing\" >&2\n  exit 1\nfi\n",
    );
    script.push_str(
        "if [ -n \"$SNAPSHOT\" ]; then\n  $SUDO mkdir -p \"$(dirname \"$SNAPSHOT\")\"\n  $SUDO tar -czf \"$SNAPSHOT\" -C \"$DEST\" .\nfi\n",
    );
    script.push_str("cd \"$DEST\"\n");

    // Chunk the removals so a very large manifest cannot exceed ARG_MAX.
    for chunk in manifest.chunks(200) {
        let mut line = String::from("$SUDO rm -f --");
        for entry in chunk {
            validate_remote_rel(&entry.path)?;
            line.push(' ');
            line.push_str(&shell_quote(&entry.path));
        }
        script.push_str(&line);
        script.push('\n');
    }
    // Pruning empty directories is cosmetic. A tree that changes while find
    // walks it makes find exit non-zero, which must not fail the reset after
    // the tracked files are already gone.
    script.push_str("$SUDO find . -mindepth 1 -depth -type d -empty -delete 2>/dev/null || true\n");
    Ok(script)
}

async fn cleanup_stage(client: &SshClient, stage_path: &str) {
    if validate_remote_root(stage_path).is_err() {
        return;
    }
    let command = format!("rm -rf {}", shell_quote(stage_path));
    let _ = client.exec(&command, &CancellationToken::new()).await;
}

fn truncate(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        value.to_owned()
    } else {
        let mut end = limit;
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &value[..end])
    }
}

pub fn ssh_config_for_server(
    server: &Server,
    secrets: &SecretManager,
) -> Result<(SshConfig, Vec<String>)> {
    let mut values = Vec::new();
    let secret = match &server.secret_ref {
        Some(reference) => secrets.get(reference)?,
        None => None,
    };
    if let Some(value) = &secret {
        values.push(value.clone());
    }

    let auth = match server.auth_type {
        crate::config::models::AuthType::KeyFile => {
            let path = server
                .key_path
                .as_deref()
                .filter(|path| !path.trim().is_empty())
                .ok_or_else(|| Error::Config("key file path is not configured".into()))?;
            SshAuth::KeyFile {
                path: expand_tilde(path),
                passphrase: secret,
            }
        }
        crate::config::models::AuthType::KeyText => SshAuth::KeyText {
            key: secret.ok_or_else(|| Error::Secret("pasted private key is not set".into()))?,
            passphrase: None,
        },
        crate::config::models::AuthType::Password => {
            SshAuth::Password(secret.ok_or_else(|| Error::Secret("password is not set".into()))?)
        }
        crate::config::models::AuthType::Agent => SshAuth::Agent,
    };

    let config = SshConfig::new(
        server.host.clone(),
        server.port,
        server.username.clone(),
        auth,
    )
    .with_fingerprint(server.host_key_fingerprint.clone());
    Ok((config, values))
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf())
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

struct LoggerState {
    writer: Option<BufWriter<std::fs::File>>,
    bytes: u64,
    truncated: bool,
}

struct RunLogger {
    run_id: String,
    path: PathBuf,
    state: Mutex<LoggerState>,
    sink: Arc<dyn EventSink>,
    secrets: Vec<String>,
}

impl RunLogger {
    fn new(run_id: &str, path: PathBuf, sink: Arc<dyn EventSink>, secrets: Vec<String>) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let writer = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok()
            .map(BufWriter::new);
        Self {
            run_id: run_id.to_owned(),
            path,
            state: Mutex::new(LoggerState {
                writer,
                bytes: 0,
                truncated: false,
            }),
            sink,
            secrets,
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn info(&self, message: &str) {
        self.write(LogStream::Info, message);
    }

    fn warn(&self, message: &str) {
        self.write(LogStream::Info, &format!("warning: {message}"));
    }

    fn error(&self, message: &str) {
        self.write(LogStream::Stderr, message);
    }

    fn stdout(&self, text: &str) {
        self.write_text(LogStream::Stdout, text);
    }

    fn stderr(&self, text: &str) {
        self.write_text(LogStream::Stderr, text);
    }

    fn host_key(&self, info: &HostKeyInfo) {
        self.info(&format!("host key {} {}", info.algorithm, info.fingerprint));
    }

    fn write_text(&self, stream: LogStream, text: &str) {
        for line in text.lines() {
            self.write(stream, line);
        }
    }

    fn write(&self, stream: LogStream, line: &str) {
        let mut line = redact_sensitive(line);
        if !self.secrets.is_empty() {
            let refs: Vec<&str> = self.secrets.iter().map(String::as_str).collect();
            line = redact_secrets(&line, &refs);
        }
        self.sink.log(&self.run_id, stream, &line);

        if let Ok(mut state) = self.state.lock() {
            if state.bytes >= MAX_LOG_BYTES {
                if !state.truncated {
                    if let Some(writer) = state.writer.as_mut() {
                        use std::io::Write as _;
                        let _ = writeln!(writer, "[log truncated at 2 MiB]");
                        let _ = writer.flush();
                    }
                    state.truncated = true;
                }
                return;
            }
            if let Some(writer) = state.writer.as_mut() {
                use std::io::Write as _;
                let tag = match stream {
                    LogStream::Stdout => "out",
                    LogStream::Stderr => "err",
                    LogStream::Info => "info",
                };
                let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                let _ = writeln!(writer, "{stamp} [{tag}] {line}");
                let _ = writer.flush();
                state.bytes += (line.len() + 40) as u64;
            }
        }
    }
}

impl std::fmt::Debug for RunLogger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunLogger")
            .field("run_id", &self.run_id)
            .field("path", &self.path)
            .finish()
    }
}

/// Exposed for callers that need the same timeout conventions.
pub const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(600);

/// Log an upload progress line every this many bytes.
const UPLOAD_PROGRESS_STEP: u64 = 5 * 1024 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_tilde() {
        let expanded = expand_tilde("~/keys/id_ed25519");
        assert!(!expanded.to_string_lossy().starts_with('~'));
    }

    #[test]
    fn truncation_respects_utf8() {
        let text = "héllo";
        assert_eq!(truncate(text, 20), text);
        assert!(truncate(text, 2).ends_with('…'));
    }
}
