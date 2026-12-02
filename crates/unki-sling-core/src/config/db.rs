//! SQLite connection management and schema migrations.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

use crate::error::{Error, Result};

const MIGRATION_1: &str = r#"
CREATE TABLE servers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  host TEXT NOT NULL,
  port INTEGER NOT NULL DEFAULT 22,
  username TEXT NOT NULL,
  auth_type TEXT NOT NULL,
  key_path TEXT,
  secret_ref TEXT,
  host_key_fingerprint TEXT,
  sudo TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE projects (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  local_path TEXT NOT NULL,
  source_mode TEXT NOT NULL,
  include_json TEXT,
  exclude_json TEXT,
  newline TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE TABLE targets (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  server_id TEXT NOT NULL REFERENCES servers(id),
  name TEXT NOT NULL,
  remote_path TEXT NOT NULL,
  owner TEXT,
  group_name TEXT,
  dir_mode TEXT,
  file_mode TEXT,
  exec_mode TEXT,
  apply_permissions INTEGER NOT NULL DEFAULT 0,
  checks_json TEXT,
  post_commands_json TEXT,
  watch INTEGER NOT NULL DEFAULT 0,
  protected INTEGER NOT NULL DEFAULT 0,
  health_json TEXT,
  created_at TEXT NOT NULL
);

CREATE TABLE manifests (
  target_id TEXT NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
  path TEXT NOT NULL,
  sha256 TEXT NOT NULL,
  size INTEGER NOT NULL,
  executable INTEGER NOT NULL DEFAULT 0,
  deployed_at TEXT NOT NULL,
  PRIMARY KEY (target_id, path)
);

CREATE TABLE runs (
  id TEXT PRIMARY KEY,
  target_id TEXT NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  mode TEXT NOT NULL,
  ref TEXT,
  started_at TEXT NOT NULL,
  finished_at TEXT,
  status TEXT NOT NULL,
  added INTEGER NOT NULL DEFAULT 0,
  changed INTEGER NOT NULL DEFAULT 0,
  deleted INTEGER NOT NULL DEFAULT 0,
  pruned INTEGER NOT NULL DEFAULT 0,
  bytes INTEGER NOT NULL DEFAULT 0,
  log_path TEXT
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE INDEX idx_targets_project ON targets(project_id);
CREATE INDEX idx_targets_server ON targets(server_id);
CREATE INDEX idx_runs_target_started ON runs(target_id, started_at DESC);
CREATE INDEX idx_manifests_target ON manifests(target_id);
"#;

/// A single SQLite database handle guarded for cross-thread use.
///
/// The desktop app performs short queries from command handlers, so a mutex is
/// both simpler and faster than a connection pool here.
#[derive(Debug)]
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Open (or create) the database at `path`, applying migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let conn = Connection::open(path)?;
        Self::from_connection(conn, true)
    }

    /// Open a throwaway in-memory database. Used by tests.
    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?, false)
    }

    fn from_connection(conn: Connection, on_disk: bool) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        if on_disk {
            conn.execute_batch("PRAGMA journal_mode = WAL;")?;
        }
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<()> {
        self.with_conn(|conn| {
            let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
            if version < 1 {
                conn.execute_batch(MIGRATION_1)?;
                conn.pragma_update(None, "user_version", 1)?;
            }
            Ok(())
        })
    }

    /// Run a closure with exclusive access to the connection.
    pub fn with_conn<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| Error::Other("database lock poisoned".into()))?;
        f(&mut guard)
    }

    /// Current schema version, exposed for diagnostics.
    pub fn user_version(&self) -> Result<i64> {
        self.with_conn(|conn| Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_reach_latest_version() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.user_version().unwrap(), 1);
    }

    #[test]
    fn foreign_keys_are_enabled() {
        let db = Database::open_in_memory().unwrap();
        let enabled: i64 = db
            .with_conn(|conn| Ok(conn.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?))
            .unwrap();
        assert_eq!(enabled, 1);
    }

    #[test]
    fn reopening_does_not_rerun_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        {
            let db = Database::open(&path).unwrap();
            assert_eq!(db.user_version().unwrap(), 1);
        }
        let db = Database::open(&path).unwrap();
        assert_eq!(db.user_version().unwrap(), 1);
    }
}
