//! Application data locations.
//!
//! Windows: configuration and database under `%APPDATA%\UnkiSling`, logs and
//! cache under `%LOCALAPPDATA%\UnkiSling`.
//! Linux: `~/.config/unki-sling` and `~/.local/share/unki-sling`.

use std::path::{Path, PathBuf};

use directories::BaseDirs;

use crate::error::{Error, Result};

const APP_FOLDER: &str = "UnkiSling";
const LINUX_APP_FOLDER: &str = "unki-sling";

/// Resolved directories used by the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
}

impl AppPaths {
    /// Discover platform directories, honouring `UNKI_SLING_CONFIG_DIR` and
    /// `UNKI_SLING_DATA_DIR` overrides.
    pub fn discover() -> Result<Self> {
        if let (Ok(config), Ok(data)) = (
            std::env::var("UNKI_SLING_CONFIG_DIR"),
            std::env::var("UNKI_SLING_DATA_DIR"),
        ) {
            let config = PathBuf::from(config);
            return Self::at(&config, &data);
        }

        let base = BaseDirs::new()
            .ok_or_else(|| Error::Config("could not determine home directory".into()))?;

        let (config_dir, data_dir) = if cfg!(windows) {
            (
                base.config_dir().join(APP_FOLDER),
                base.data_local_dir().join(APP_FOLDER),
            )
        } else {
            (
                base.config_dir().join(LINUX_APP_FOLDER),
                base.data_local_dir().join(LINUX_APP_FOLDER),
            )
        };

        Ok(Self {
            cache_dir: data_dir.join("cache"),
            config_dir,
            data_dir,
        })
    }

    /// Build paths from explicit directories. Used by tests and callers that
    /// supply their own locations.
    pub fn at(config_dir: impl AsRef<Path>, data_dir: impl AsRef<Path>) -> Result<Self> {
        let config_dir = config_dir.as_ref().to_path_buf();
        let data_dir = data_dir.as_ref().to_path_buf();
        if config_dir.as_os_str().is_empty() || data_dir.as_os_str().is_empty() {
            return Err(Error::Config("empty application directory".into()));
        }
        Ok(Self {
            cache_dir: data_dir.join("cache"),
            config_dir,
            data_dir,
        })
    }

    /// Create every directory the application writes to.
    pub fn ensure(&self) -> Result<()> {
        for dir in [&self.config_dir, &self.data_dir, &self.cache_dir] {
            std::fs::create_dir_all(dir).map_err(|e| Error::io(dir.clone(), e))?;
        }
        std::fs::create_dir_all(self.logs_dir()).map_err(|e| Error::io(self.logs_dir(), e))?;
        Ok(())
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn database_path(&self) -> PathBuf {
        self.config_dir.join("unki-sling.db")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }

    pub fn run_logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs").join("runs")
    }

    /// Location of the age-encrypted fallback vault.
    pub fn secrets_path(&self) -> PathBuf {
        self.config_dir.join("secrets.age")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_paths_are_stable() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path().join("c"), dir.path().join("d")).unwrap();
        assert_eq!(
            paths.database_path(),
            dir.path().join("c").join("unki-sling.db")
        );
        assert_eq!(
            paths.secrets_path(),
            dir.path().join("c").join("secrets.age")
        );
        assert_eq!(paths.data_dir(), dir.path().join("d"));
    }

    #[test]
    fn ensure_creates_directories() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::at(dir.path().join("c"), dir.path().join("d")).unwrap();
        paths.ensure().unwrap();
        assert!(paths.logs_dir().is_dir());
        assert!(paths.cache_dir().is_dir());
    }
}
