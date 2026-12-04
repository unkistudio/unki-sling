//! Typed CRUD access over the SQLite schema.

use std::str::FromStr;
use std::sync::Arc;

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::config::db::Database;
use crate::config::deployment::{DeploymentDetail, DeploymentDraft, DeploymentSummary};
use crate::config::models::{
    AppSettings, AuthType, CheckSpec, HealthSpec, ManifestEntry, NewlinePolicy, Project, Revision,
    Run, RunKind, RunMode, RunStatus, Server, SourceMode, Target,
};
use crate::error::{Error, Result};

/// Cloneable handle to the application database.
#[derive(Clone, Debug)]
pub struct Store {
    db: Arc<Database>,
}

impl Store {
    /// Open the store at the given path.
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Ok(Self {
            db: Arc::new(Database::open(path)?),
        })
    }

    /// Open an in-memory store, mainly for tests.
    pub fn in_memory() -> Result<Self> {
        Ok(Self {
            db: Arc::new(Database::open_in_memory()?),
        })
    }

    /// Wrap an existing database handle.
    pub fn from_database(db: Arc<Database>) -> Self {
        Self { db }
    }

    pub fn database(&self) -> &Arc<Database> {
        &self.db
    }

    // ---------------------------------------------------------------- servers

    pub fn list_servers(&self) -> Result<Vec<Server>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, host, port, username, auth_type, key_path, secret_ref,
                        host_key_fingerprint, sudo, created_at
                 FROM servers ORDER BY name COLLATE NOCASE",
            )?;
            let rows = stmt.query_map([], server_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn get_server(&self, id: &str) -> Result<Server> {
        self.db
            .with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, name, host, port, username, auth_type, key_path, secret_ref,
                            host_key_fingerprint, sudo, created_at
                     FROM servers WHERE id = ?1",
                )?;
                stmt.query_row([id], server_from_row)
                    .optional()
                    .map_err(Error::from)
            })?
            .ok_or_else(|| Error::NotFound(format!("server {id}")))
    }

    pub fn find_server(&self, id_or_name: &str) -> Result<Server> {
        self.get_server(id_or_name).or_else(|_| {
            self.list_servers()?
                .into_iter()
                .find(|s| s.name == id_or_name)
                .ok_or_else(|| Error::NotFound(format!("server {id_or_name}")))
        })
    }

    pub fn save_server(&self, server: &Server) -> Result<Server> {
        let server = server.clone().prepared();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO servers
                    (id, name, host, port, username, auth_type, key_path, secret_ref,
                     host_key_fingerprint, sudo, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name, host = excluded.host, port = excluded.port,
                    username = excluded.username, auth_type = excluded.auth_type,
                    key_path = excluded.key_path, secret_ref = excluded.secret_ref,
                    host_key_fingerprint = excluded.host_key_fingerprint,
                    sudo = excluded.sudo",
                params![
                    server.id,
                    server.name,
                    server.host,
                    server.port,
                    server.username,
                    server.auth_type.as_str(),
                    server.key_path,
                    server.secret_ref,
                    server.host_key_fingerprint,
                    server.sudo,
                    server.created_at,
                ],
            )?;
            Ok(())
        })?;
        Ok(server)
    }

    pub fn delete_server(&self, id: &str) -> Result<()> {
        self.db.with_conn(|conn| {
            let targets: i64 = conn.query_row(
                "SELECT COUNT(*) FROM targets WHERE server_id = ?1",
                [id],
                |row| row.get(0),
            )?;
            if targets > 0 {
                return Err(Error::InvalidInput(format!(
                    "server is still used by {targets} target(s); delete those first"
                )));
            }
            conn.execute("DELETE FROM servers WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    pub fn set_host_fingerprint(&self, server_id: &str, fingerprint: &str) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE servers SET host_key_fingerprint = ?2 WHERE id = ?1",
                params![server_id, fingerprint],
            )?;
            Ok(())
        })
    }

    // --------------------------------------------------------------- projects

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, local_path, source_mode, include_json, exclude_json,
                        newline, created_at
                 FROM projects ORDER BY name COLLATE NOCASE",
            )?;
            let rows = stmt.query_map([], project_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn get_project(&self, id: &str) -> Result<Project> {
        self.db
            .with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, name, local_path, source_mode, include_json, exclude_json,
                            newline, created_at
                     FROM projects WHERE id = ?1",
                )?;
                stmt.query_row([id], project_from_row)
                    .optional()
                    .map_err(Error::from)
            })?
            .ok_or_else(|| Error::NotFound(format!("project {id}")))
    }

    pub fn find_project(&self, id_or_name: &str) -> Result<Project> {
        self.get_project(id_or_name).or_else(|_| {
            self.list_projects()?
                .into_iter()
                .find(|p| p.name == id_or_name)
                .ok_or_else(|| Error::NotFound(format!("project {id_or_name}")))
        })
    }

    pub fn save_project(&self, project: &Project) -> Result<Project> {
        let project = project.clone().prepared();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO projects
                    (id, name, local_path, source_mode, include_json, exclude_json,
                     newline, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name, local_path = excluded.local_path,
                    source_mode = excluded.source_mode, include_json = excluded.include_json,
                    exclude_json = excluded.exclude_json, newline = excluded.newline",
                params![
                    project.id,
                    project.name,
                    project.local_path,
                    project.source_mode.as_str(),
                    json_text(&project.include)?,
                    json_text(&project.exclude)?,
                    project.newline.as_str(),
                    project.created_at,
                ],
            )?;
            Ok(())
        })?;
        Ok(project)
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM projects WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    // ---------------------------------------------------------------- targets

    pub fn list_targets(&self, project_id: Option<&str>) -> Result<Vec<Target>> {
        self.db.with_conn(|conn| {
            let sql = "SELECT id, project_id, server_id, name, remote_path, owner, group_name,
                              dir_mode, file_mode, exec_mode, apply_permissions, checks_json,
                              post_commands_json, watch, protected, health_json, created_at
                       FROM targets";
            let map = |row: &Row<'_>| target_from_row(row);
            match project_id {
                Some(id) => {
                    let mut stmt = conn.prepare(&format!(
                        "{sql} WHERE project_id = ?1 ORDER BY name COLLATE NOCASE"
                    ))?;
                    let rows = stmt.query_map([id], map)?;
                    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
                }
                None => {
                    let mut stmt = conn.prepare(&format!("{sql} ORDER BY name COLLATE NOCASE"))?;
                    let rows = stmt.query_map([], map)?;
                    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
                }
            }
        })
    }

    pub fn get_target(&self, id: &str) -> Result<Target> {
        self.db
            .with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, project_id, server_id, name, remote_path, owner, group_name,
                            dir_mode, file_mode, exec_mode, apply_permissions, checks_json,
                            post_commands_json, watch, protected, health_json, created_at
                     FROM targets WHERE id = ?1",
                )?;
                stmt.query_row([id], target_from_row)
                    .optional()
                    .map_err(Error::from)
            })?
            .ok_or_else(|| Error::NotFound(format!("target {id}")))
    }

    pub fn find_target(&self, id_or_name: &str) -> Result<Target> {
        self.get_target(id_or_name).or_else(|_| {
            self.list_targets(None)?
                .into_iter()
                .find(|t| t.name == id_or_name)
                .ok_or_else(|| Error::NotFound(format!("target {id_or_name}")))
        })
    }

    pub fn save_target(&self, target: &Target) -> Result<Target> {
        let target = target.clone().prepared();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO targets
                    (id, project_id, server_id, name, remote_path, owner, group_name,
                     dir_mode, file_mode, exec_mode, apply_permissions, checks_json,
                     post_commands_json, watch, protected, health_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                         ?16, ?17)
                 ON CONFLICT(id) DO UPDATE SET
                    project_id = excluded.project_id, server_id = excluded.server_id,
                    name = excluded.name, remote_path = excluded.remote_path,
                    owner = excluded.owner, group_name = excluded.group_name,
                    dir_mode = excluded.dir_mode, file_mode = excluded.file_mode,
                    exec_mode = excluded.exec_mode,
                    apply_permissions = excluded.apply_permissions,
                    checks_json = excluded.checks_json,
                    post_commands_json = excluded.post_commands_json,
                    watch = excluded.watch, protected = excluded.protected,
                    health_json = excluded.health_json",
                params![
                    target.id,
                    target.project_id,
                    target.server_id,
                    target.name,
                    target.remote_path,
                    target.owner,
                    target.group_name,
                    target.dir_mode,
                    target.file_mode,
                    target.exec_mode,
                    target.apply_permissions as i64,
                    json_text(&target.checks)?,
                    json_text(&target.post_commands)?,
                    target.watch as i64,
                    target.protected as i64,
                    match &target.health {
                        Some(h) => Some(json_text(h)?),
                        None => None,
                    },
                    target.created_at,
                ],
            )?;
            Ok(())
        })?;
        Ok(target)
    }

    pub fn delete_target(&self, id: &str) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM targets WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    pub fn set_watch(&self, target_id: &str, enabled: bool) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE targets SET watch = ?2 WHERE id = ?1",
                params![target_id, enabled as i64],
            )?;
            Ok(())
        })
    }

    // ------------------------------------------------------------ deployments

    /// Load the card summary for one deployment (stored as a target).
    pub fn deployment_summary(&self, target_id: &str) -> Result<DeploymentSummary> {
        let target = self.get_target(target_id)?;
        let project = self.get_project(&target.project_id)?;
        let server = self.get_server(&target.server_id)?;
        let run = self.list_runs(Some(&target.id), 1, 0)?.into_iter().next();
        Ok(DeploymentSummary::from_parts(
            &target, &project, &server, run,
        ))
    }

    pub fn deployment_detail(&self, target_id: &str) -> Result<DeploymentDetail> {
        let summary = self.deployment_summary(target_id)?;
        let target = self.get_target(target_id)?;
        let project = self.get_project(&target.project_id)?;
        let server = self.get_server(&target.server_id)?;
        Ok(DeploymentDetail {
            summary,
            target,
            project,
            server,
        })
    }

    pub fn list_deployments(&self) -> Result<Vec<DeploymentSummary>> {
        let mut deployments = Vec::new();
        for target in self.list_targets(None)? {
            let project = self.get_project(&target.project_id)?;
            let server = self.get_server(&target.server_id)?;
            let run = self.list_runs(Some(&target.id), 1, 0)?.into_iter().next();
            deployments.push(DeploymentSummary::from_parts(
                &target, &project, &server, run,
            ));
        }
        deployments.sort_by(|left, right| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        });
        Ok(deployments)
    }

    /// Create or update the project and target rows behind a deployment.
    ///
    /// The server (and any new secret) is resolved by the caller because
    /// keychain writes are not part of a SQLite transaction.
    pub fn save_deployment(
        &self,
        draft: &DeploymentDraft,
        server_id: &str,
    ) -> Result<DeploymentSummary> {
        draft.validate()?;
        self.get_server(server_id)?;

        if let Some(id) = draft.id.as_deref() {
            let target = self.get_target(id)?;
            let project = self.get_project(&target.project_id)?;
            let project = draft.update_project(&project);
            self.save_project(&project)?;

            let mut target = target;
            target.server_id = server_id.to_owned();
            draft.apply_to_target(&mut target);
            self.save_target(&target)?;
            self.deployment_summary(&target.id)
        } else {
            let project = self.save_project(&draft.to_project(String::new()))?;
            let mut target = Target::new(
                &project.id,
                server_id,
                draft.normalized_name(),
                draft.remote_path.trim(),
            )
            .prepared();
            draft.apply_to_target(&mut target);
            match self.save_target(&target) {
                Ok(target) => self.deployment_summary(&target.id),
                Err(error) => {
                    let _ = self.delete_project(&project.id);
                    Err(error)
                }
            }
        }
    }

    /// Delete a deployment and its hidden project when nothing else uses it.
    pub fn delete_deployment(&self, target_id: &str) -> Result<()> {
        let target = self.get_target(target_id)?;
        self.delete_target(target_id)?;
        if self.list_targets(Some(&target.project_id))?.is_empty() {
            self.delete_project(&target.project_id)?;
        }
        Ok(())
    }

    // -------------------------------------------------------------- manifests

    pub fn manifest(&self, target_id: &str) -> Result<Vec<ManifestEntry>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT target_id, path, sha256, size, executable, deployed_at
                 FROM manifests WHERE target_id = ?1 ORDER BY path",
            )?;
            let rows = stmt.query_map([target_id], |row| {
                Ok(ManifestEntry {
                    target_id: row.get(0)?,
                    path: row.get(1)?,
                    sha256: row.get(2)?,
                    size: row.get(3)?,
                    executable: row.get::<_, i64>(4)? != 0,
                    deployed_at: row.get(5)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Insert or update manifest rows and delete pruned rows in one transaction.
    pub fn commit_manifest(
        &self,
        target_id: &str,
        upserts: &[ManifestEntry],
        deleted_paths: &[String],
    ) -> Result<()> {
        self.db.with_conn(|conn| {
            let tx = conn.transaction()?;
            {
                let mut upsert = tx.prepare(
                    "INSERT INTO manifests
                        (target_id, path, sha256, size, executable, deployed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(target_id, path) DO UPDATE SET
                        sha256 = excluded.sha256, size = excluded.size,
                        executable = excluded.executable,
                        deployed_at = excluded.deployed_at",
                )?;
                for entry in upserts {
                    upsert.execute(params![
                        entry.target_id,
                        entry.path,
                        entry.sha256,
                        entry.size,
                        entry.executable as i64,
                        entry.deployed_at,
                    ])?;
                }
            }
            {
                let mut delete =
                    tx.prepare("DELETE FROM manifests WHERE target_id = ?1 AND path = ?2")?;
                for path in deleted_paths {
                    delete.execute(params![target_id, path])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn clear_manifest(&self, target_id: &str) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute("DELETE FROM manifests WHERE target_id = ?1", [target_id])?;
            Ok(())
        })
    }

    // ------------------------------------------------------------------- runs

    pub fn insert_run(&self, run: &Run) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO runs
                    (id, target_id, kind, mode, ref, started_at, finished_at, status,
                     added, changed, deleted, pruned, bytes, log_path)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    run.id,
                    run.target_id,
                    run.kind.as_str(),
                    run.mode.as_str(),
                    run.git_ref,
                    run.started_at,
                    run.finished_at,
                    run.status.as_str(),
                    run.added,
                    run.changed,
                    run.deleted,
                    run.pruned,
                    run.bytes,
                    run.log_path,
                ],
            )?;
            Ok(())
        })
    }

    pub fn update_run(&self, run: &Run) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE runs SET finished_at = ?2, status = ?3, added = ?4, changed = ?5,
                                 deleted = ?6, pruned = ?7, bytes = ?8, log_path = ?9
                 WHERE id = ?1",
                params![
                    run.id,
                    run.finished_at,
                    run.status.as_str(),
                    run.added,
                    run.changed,
                    run.deleted,
                    run.pruned,
                    run.bytes,
                    run.log_path,
                ],
            )?;
            Ok(())
        })
    }

    pub fn get_run(&self, id: &str) -> Result<Run> {
        self.db
            .with_conn(|conn| {
                let mut stmt = conn.prepare(
                    "SELECT id, target_id, kind, mode, ref, started_at, finished_at, status,
                            added, changed, deleted, pruned, bytes, log_path
                     FROM runs WHERE id = ?1",
                )?;
                stmt.query_row([id], run_from_row)
                    .optional()
                    .map_err(Error::from)
            })?
            .ok_or_else(|| Error::NotFound(format!("run {id}")))
    }

    pub fn list_runs(&self, target_id: Option<&str>, limit: u32, offset: u32) -> Result<Vec<Run>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, target_id, kind, mode, ref, started_at, finished_at, status,
                        added, changed, deleted, pruned, bytes, log_path
                 FROM runs
                 WHERE (?1 IS NULL OR target_id = ?1)
                 ORDER BY started_at DESC LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(params![target_id, limit, offset], run_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Mark runs left in `running` by an earlier session as cancelled.
    ///
    /// Nothing in this process owns them, so without this a crash or forced
    /// quit leaves the run looking active in the UI forever.
    pub fn cancel_interrupted_runs(&self) -> Result<usize> {
        let finished_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        self.db.with_conn(|conn| {
            let updated = conn.execute(
                "UPDATE runs SET status = 'cancelled', finished_at = ?1 WHERE status = 'running'",
                [finished_at],
            )?;
            Ok(updated)
        })
    }

    pub fn prune_runs(&self, older_than_days: u32) -> Result<usize> {
        let cutoff = chrono::Utc::now() - chrono::Duration::days(i64::from(older_than_days));
        let cutoff = cutoff.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        self.db.with_conn(|conn| {
            let removed = conn.execute(
                "DELETE FROM runs WHERE started_at < ?1 AND status != 'running'",
                [cutoff],
            )?;
            Ok(removed)
        })
    }

    // --------------------------------------------------------------- settings

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.db.with_conn(|conn| {
            let value = conn
                .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?;
            Ok(value)
        })
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
            Ok(())
        })
    }

    pub fn load_settings(&self) -> Result<AppSettings> {
        let mut settings = AppSettings::default();
        if let Some(v) = self.get_setting("max_concurrent_runs")? {
            settings.max_concurrent_runs = v.parse().unwrap_or(settings.max_concurrent_runs);
        }
        if let Some(v) = self.get_setting("log_retention_days")? {
            settings.log_retention_days = v.parse().unwrap_or(settings.log_retention_days);
        }
        if let Some(v) = self.get_setting("snapshots_enabled")? {
            settings.snapshots_enabled = v == "true";
        }
        if let Some(v) = self.get_setting("snapshot_retention")? {
            settings.snapshot_retention = v.parse().unwrap_or(settings.snapshot_retention);
        }
        if let Some(v) = self.get_setting("autostart")? {
            settings.autostart = v == "true";
        }
        if let Some(v) = self.get_setting("remote_stage_base")? {
            settings.remote_stage_base = v;
        }
        if let Some(v) = self.get_setting("snapshot_path")? {
            settings.snapshot_path = v;
        }
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        self.set_setting(
            "max_concurrent_runs",
            &settings.max_concurrent_runs.max(1).to_string(),
        )?;
        self.set_setting(
            "log_retention_days",
            &settings.log_retention_days.to_string(),
        )?;
        self.set_setting(
            "snapshots_enabled",
            if settings.snapshots_enabled {
                "true"
            } else {
                "false"
            },
        )?;
        self.set_setting(
            "snapshot_retention",
            &settings.snapshot_retention.to_string(),
        )?;
        self.set_setting(
            "autostart",
            if settings.autostart { "true" } else { "false" },
        )?;
        self.set_setting("remote_stage_base", &settings.remote_stage_base)?;
        self.set_setting("snapshot_path", &settings.snapshot_path)?;
        Ok(())
    }
}

// -------------------------------------------------------------------- helpers

fn json_text<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?)
}

fn json_or_default<T: DeserializeOwned + Default>(text: Option<String>) -> T {
    text.and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn column<T: FromStr>(row: &Row<'_>, index: usize) -> rusqlite::Result<T>
where
    T::Err: std::fmt::Display,
{
    let text: String = row.get(index)?;
    T::from_str(&text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                err.to_string(),
            )),
        )
    })
}

fn server_from_row(row: &Row<'_>) -> rusqlite::Result<Server> {
    Ok(Server {
        id: row.get(0)?,
        name: row.get(1)?,
        host: row.get(2)?,
        port: row.get(3)?,
        username: row.get(4)?,
        auth_type: column::<AuthType>(row, 5)?,
        key_path: row.get(6)?,
        secret_ref: row.get(7)?,
        host_key_fingerprint: row.get(8)?,
        sudo: row.get(9)?,
        created_at: row.get(10)?,
    })
}

fn project_from_row(row: &Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        local_path: row.get(2)?,
        source_mode: column::<SourceMode>(row, 3)?,
        include: json_or_default(row.get(4)?),
        exclude: json_or_default(row.get(5)?),
        newline: column::<NewlinePolicy>(row, 6)?,
        created_at: row.get(7)?,
    })
}

fn target_from_row(row: &Row<'_>) -> rusqlite::Result<Target> {
    let health_text: Option<String> = row.get(15)?;
    Ok(Target {
        id: row.get(0)?,
        project_id: row.get(1)?,
        server_id: row.get(2)?,
        name: row.get(3)?,
        remote_path: row.get(4)?,
        owner: row.get(5)?,
        group_name: row.get(6)?,
        dir_mode: row.get(7)?,
        file_mode: row.get(8)?,
        exec_mode: row.get(9)?,
        apply_permissions: row.get::<_, i64>(10)? != 0,
        checks: json_or_default::<Vec<CheckSpec>>(row.get(11)?),
        post_commands: json_or_default::<Vec<String>>(row.get(12)?),
        watch: row.get::<_, i64>(13)? != 0,
        protected: row.get::<_, i64>(14)? != 0,
        health: health_text.and_then(|t| serde_json::from_str::<HealthSpec>(&t).ok()),
        created_at: row.get(16)?,
    })
}

fn run_from_row(row: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        target_id: row.get(1)?,
        kind: column::<RunKind>(row, 2)?,
        mode: column::<RunMode>(row, 3)?,
        git_ref: row.get(4)?,
        started_at: row.get(5)?,
        finished_at: row.get(6)?,
        status: column::<RunStatus>(row, 7)?,
        added: row.get(8)?,
        changed: row.get(9)?,
        deleted: row.get(10)?,
        pruned: row.get(11)?,
        bytes: row.get(12)?,
        log_path: row.get(13)?,
    })
}

/// Small helper retained for callers that need an empty revision list type.
pub fn empty_revisions() -> Vec<Revision> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::in_memory().unwrap()
    }

    fn sample_server() -> Server {
        Server::new("prod", "example.org", "deploy").prepared()
    }

    fn sample_project() -> Project {
        Project::new("site", "/tmp/site").prepared()
    }

    #[test]
    fn server_crud_round_trip() {
        let store = store();
        let server = sample_server();
        store.save_server(&server).unwrap();
        let loaded = store.get_server(&server.id).unwrap();
        assert_eq!(loaded, server);
        assert_eq!(store.find_server("prod").unwrap().id, server.id);
        store.delete_server(&server.id).unwrap();
        assert!(store.get_server(&server.id).is_err());
    }

    #[test]
    fn save_methods_return_generated_ids_and_update_in_place() {
        let store = store();
        let saved_server = store
            .save_server(&Server::new("new", "example.org", "deploy"))
            .unwrap();
        let saved_project = store
            .save_project(&Project::new("site", "/tmp/site"))
            .unwrap();
        let saved_target = store
            .save_target(&Target::new(
                &saved_project.id,
                &saved_server.id,
                "web",
                "/srv/web",
            ))
            .unwrap();

        assert!(!saved_server.id.is_empty());
        assert!(!saved_project.id.is_empty());
        assert!(!saved_target.id.is_empty());
        assert_eq!(store.list_servers().unwrap().len(), 1);

        let mut update = saved_server.clone();
        update.name = "renamed".into();
        let updated = store.save_server(&update).unwrap();
        assert_eq!(updated.id, saved_server.id);
        assert_eq!(store.list_servers().unwrap().len(), 1);
    }

    #[test]
    fn project_lists_survive_json_columns() {
        let store = store();
        let mut project = sample_project();
        project.include = vec!["src".into(), "index".into()];
        project.exclude = vec!["*.log".into()];
        project.newline = NewlinePolicy::Lf;
        project.source_mode = SourceMode::Git;
        store.save_project(&project).unwrap();
        let loaded = store.get_project(&project.id).unwrap();
        assert_eq!(loaded.include, project.include);
        assert_eq!(loaded.exclude, project.exclude);
        assert_eq!(loaded.newline, NewlinePolicy::Lf);
    }

    #[test]
    fn target_crud_round_trip() {
        let store = store();
        let server = sample_server();
        let project = sample_project();
        store.save_server(&server).unwrap();
        store.save_project(&project).unwrap();

        let mut target = Target::new(&project.id, &server.id, "web", "/srv/web").prepared();
        target.apply_permissions = true;
        target.checks = vec![CheckSpec::new("php", "php -l")];
        target.post_commands = vec!["echo done".into()];
        target.health = Some(HealthSpec {
            http_url: Some("https://example.org".into()),
            expected_status: Some(200),
            ..HealthSpec::default()
        });
        store.save_target(&target).unwrap();

        let loaded = store.get_target(&target.id).unwrap();
        assert_eq!(loaded.checks, target.checks);
        assert_eq!(loaded.post_commands, target.post_commands);
        assert_eq!(loaded.health, target.health);
        assert_eq!(store.list_targets(Some(&project.id)).unwrap().len(), 1);
    }

    #[test]
    fn deleting_project_cascades_targets() {
        let store = store();
        let server = sample_server();
        let project = sample_project();
        store.save_server(&server).unwrap();
        store.save_project(&project).unwrap();
        let target = Target::new(&project.id, &server.id, "web", "/srv/web").prepared();
        store.save_target(&target).unwrap();
        store.delete_project(&project.id).unwrap();
        assert!(store.get_target(&target.id).is_err());
    }

    #[test]
    fn deleting_referenced_server_is_refused() {
        let store = store();
        let server = sample_server();
        let project = sample_project();
        store.save_server(&server).unwrap();
        store.save_project(&project).unwrap();
        let target = Target::new(&project.id, &server.id, "web", "/srv/web").prepared();
        store.save_target(&target).unwrap();
        assert!(store.delete_server(&server.id).is_err());
    }

    #[test]
    fn manifest_commit_upserts_and_prunes() {
        let store = store();
        let server = sample_server();
        let project = sample_project();
        store.save_server(&server).unwrap();
        store.save_project(&project).unwrap();
        let target = Target::new(&project.id, &server.id, "web", "/srv/web").prepared();
        store.save_target(&target).unwrap();

        let entry = |path: &str, hash: &str| ManifestEntry {
            target_id: target.id.clone(),
            path: path.into(),
            sha256: hash.into(),
            size: 3,
            executable: false,
            deployed_at: "2026-01-01T00:00:00Z".into(),
        };

        store
            .commit_manifest(
                &target.id,
                &[entry("a.php", "aaa"), entry("b.php", "bbb")],
                &[],
            )
            .unwrap();
        store
            .commit_manifest(&target.id, &[entry("a.php", "zzz")], &["b.php".into()])
            .unwrap();

        let manifest = store.manifest(&target.id).unwrap();
        assert_eq!(manifest.len(), 1);
        assert_eq!(manifest[0].sha256, "zzz");
    }

    #[test]
    fn deployment_round_trip_updates_and_deletes() {
        let store = store();
        let server = store.save_server(&sample_server()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.php"), b"<?php").unwrap();

        let draft = DeploymentDraft {
            name: "Site".into(),
            local_path: dir.path().to_string_lossy().into_owned(),
            remote_path: "/srv/site".into(),
            newline: NewlinePolicy::Lf,
            ..DeploymentDraft::default()
        };
        let saved = store.save_deployment(&draft, &server.id).unwrap();
        assert!(!saved.id.is_empty());
        assert_eq!(saved.name, "Site");
        assert_eq!(store.list_deployments().unwrap().len(), 1);

        let detail = store.deployment_detail(&saved.id).unwrap();
        assert_eq!(detail.project.local_path, draft.local_path);
        assert_eq!(detail.project.newline, NewlinePolicy::Lf);

        let mut update = draft.clone();
        update.id = Some(saved.id.clone());
        update.name = "Renamed".into();
        update.remote_path = "/srv/other".into();
        let updated = store.save_deployment(&update, &server.id).unwrap();
        assert_eq!(updated.id, saved.id);
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.remote_path, "/srv/other");
        assert_eq!(store.list_projects().unwrap().len(), 1);

        store.delete_deployment(&saved.id).unwrap();
        assert!(store.list_deployments().unwrap().is_empty());
        assert!(store.list_projects().unwrap().is_empty());
    }

    #[test]
    fn run_lifecycle_and_settings() {
        let store = store();
        let server = sample_server();
        let project = sample_project();
        store.save_server(&server).unwrap();
        store.save_project(&project).unwrap();
        let target = Target::new(&project.id, &server.id, "web", "/srv/web").prepared();
        store.save_target(&target).unwrap();

        let mut run = Run {
            id: "run-1".into(),
            target_id: target.id.clone(),
            kind: RunKind::Deploy,
            mode: RunMode::Apply,
            git_ref: None,
            started_at: "2026-01-01T00:00:00Z".into(),
            finished_at: None,
            status: RunStatus::Running,
            added: 0,
            changed: 0,
            deleted: 0,
            pruned: 0,
            bytes: 0,
            log_path: None,
        };
        store.insert_run(&run).unwrap();
        run.status = RunStatus::Ok;
        run.added = 4;
        store.update_run(&run).unwrap();
        assert_eq!(store.get_run("run-1").unwrap().added, 4);
        assert_eq!(store.list_runs(Some(&target.id), 10, 0).unwrap().len(), 1);

        let settings = AppSettings {
            max_concurrent_runs: 3,
            autostart: true,
            ..AppSettings::default()
        };
        store.save_settings(&settings).unwrap();
        assert_eq!(store.load_settings().unwrap(), settings);
    }
}
