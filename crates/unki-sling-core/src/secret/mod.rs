//! Secret storage: OS keychain with an age-encrypted vault fallback.
//!
//! Secret values never enter SQLite. A [`Server`](crate::config::models::Server)
//! stores only a `secret_ref` UUID, which is the keychain account name.

mod redact;
mod vault;

use std::path::Path;
use std::sync::Mutex;

use crate::error::{Error, Result};

pub use redact::{redact_secrets, redact_sensitive};
pub use vault::Vault;

/// Outcome of asking whether a secret exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretStatus {
    Set,
    NotSet,
    /// The age fallback is available but has not been unlocked.
    Locked,
}

impl SecretStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::NotSet => "not_set",
            Self::Locked => "locked",
        }
    }
}

/// Front-end for keychain and vault access.
#[derive(Debug)]
pub struct SecretManager {
    service: String,
    vault: Vault,
    keyring_usable: Mutex<Option<bool>>,
}

impl SecretManager {
    pub fn new(config_dir: impl AsRef<Path>, service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            vault: Vault::new(config_dir.as_ref().join("secrets.age")),
            keyring_usable: Mutex::new(None),
        }
    }

    /// Build a manager using the default keychain service name.
    pub fn with_default_service(config_dir: impl AsRef<Path>) -> Self {
        Self::new(config_dir, crate::SECRET_SERVICE)
    }

    /// Generate a new opaque account identifier.
    pub fn generate_ref() -> String {
        uuid::Uuid::new_v4().to_string()
    }

    /// Unlock the fallback vault with a passphrase. Safe to call repeatedly.
    pub fn unlock_vault(&self, passphrase: &str) -> Result<()> {
        self.vault.unlock(passphrase)
    }

    pub fn vault_locked(&self) -> bool {
        self.vault.is_locked()
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, account)
            .map_err(|e| Error::Secret(format!("keychain entry unavailable: {e}")))
    }

    fn keyring_works(&self) -> bool {
        if let Ok(guard) = self.keyring_usable.lock()
            && let Some(value) = *guard
        {
            return value;
        }
        true
    }

    fn record_keyring(&self, usable: bool) {
        if let Ok(mut guard) = self.keyring_usable.lock() {
            *guard = Some(usable);
        }
    }

    /// Store a secret, preferring the OS keychain and falling back to the age
    /// vault when the keychain is unavailable.
    pub fn set(&self, account: &str, value: &str) -> Result<()> {
        if self.keyring_works()
            && let Ok(entry) = self.entry(account)
        {
            match entry.set_password(value) {
                Ok(()) => {
                    self.record_keyring(true);
                    // Remove a stale vault copy so there is a single source of truth.
                    let _ = self.vault.remove(account);
                    return Ok(());
                }
                Err(_) => self.record_keyring(false),
            }
        }
        self.vault.insert(account, value)
    }

    /// Retrieve a secret. Returns `Ok(None)` when no secret is stored.
    pub fn get(&self, account: &str) -> Result<Option<String>> {
        if self.keyring_works()
            && let Ok(entry) = self.entry(account)
        {
            match entry.get_password() {
                Ok(value) => {
                    self.record_keyring(true);
                    return Ok(Some(value));
                }
                Err(keyring::Error::NoEntry) => {
                    self.record_keyring(true);
                }
                Err(_) => self.record_keyring(false),
            }
        }
        match self.vault.get(account) {
            Ok(value) => Ok(value),
            Err(Error::Secret(_)) if self.vault.is_locked() => Err(Error::Secret(
                "secret vault is locked; unlock it with the vault passphrase".into(),
            )),
            Err(err) => Err(err),
        }
    }

    /// Like [`get`](Self::get) but turns a missing secret into an error.
    pub fn require(&self, account: &str) -> Result<String> {
        self.get(account)?
            .ok_or_else(|| Error::Secret("required secret is not set".into()))
    }

    /// Report whether a secret exists without revealing it.
    pub fn status(&self, account: &str) -> Result<SecretStatus> {
        if self.keyring_works()
            && let Ok(entry) = self.entry(account)
        {
            match entry.get_password() {
                Ok(_) => return Ok(SecretStatus::Set),
                Err(keyring::Error::NoEntry) => {}
                Err(_) => self.record_keyring(false),
            }
        }
        if self.vault.is_locked() {
            return Ok(SecretStatus::Locked);
        }
        Ok(match self.vault.get(account)? {
            Some(_) => SecretStatus::Set,
            None => SecretStatus::NotSet,
        })
    }

    /// Delete a secret from every backend. Missing secrets are not an error.
    pub fn delete(&self, account: &str) -> Result<()> {
        if let Ok(entry) = self.entry(account) {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(_) => {
                    self.record_keyring(false);
                }
            }
        }
        if !self.vault.is_locked() {
            self.vault.remove(account)?;
        }
        Ok(())
    }

    /// The vault file path, exposed for diagnostics.
    pub fn vault_path(&self) -> &Path {
        self.vault.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_round_trip_requires_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let manager = SecretManager::new(dir.path(), "unki-sling-test");
        assert_eq!(manager.status("acc").unwrap(), SecretStatus::Locked);
        manager
            .unlock_vault("correct horse battery staple")
            .unwrap();
        assert_eq!(manager.status("acc").unwrap(), SecretStatus::NotSet);
        assert!(manager.get("acc").unwrap().is_none());
    }

    #[test]
    fn vault_persists_between_instances() {
        let dir = tempfile::tempdir().unwrap();
        {
            let manager = SecretManager::new(dir.path(), "unki-sling-test");
            manager.unlock_vault("passphrase").unwrap();
            manager.vault.insert("acc", "s3cret").unwrap();
        }
        let manager = SecretManager::new(dir.path(), "unki-sling-test");
        manager.unlock_vault("passphrase").unwrap();
        assert_eq!(manager.vault.get("acc").unwrap().as_deref(), Some("s3cret"));
    }

    #[test]
    fn wrong_passphrase_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        {
            let manager = SecretManager::new(dir.path(), "unki-sling-test");
            manager.unlock_vault("right").unwrap();
            manager.vault.insert("acc", "value").unwrap();
        }
        let manager = SecretManager::new(dir.path(), "unki-sling-test");
        assert!(manager.unlock_vault("wrong").is_err());
    }

    #[test]
    fn generated_refs_are_unique() {
        assert_ne!(SecretManager::generate_ref(), SecretManager::generate_ref());
    }
}
