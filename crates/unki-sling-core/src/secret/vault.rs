//! age-encrypted fallback vault.
//!
//! The whole secret map is encrypted with a human passphrase held only in
//! memory. The passphrase is never written to disk.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use secrecy::SecretString;
use zeroize::Zeroizing;

use crate::error::{Error, Result};

/// Passphrase-protected secret store.
#[derive(Debug)]
pub struct Vault {
    path: PathBuf,
    passphrase: Mutex<Option<Zeroizing<String>>>,
}

impl Vault {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            passphrase: Mutex::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_locked(&self) -> bool {
        self.passphrase
            .lock()
            .map(|guard| guard.is_none())
            .unwrap_or(true)
    }

    /// Unlock and verify the passphrase by decrypting the file if it exists.
    pub fn unlock(&self, passphrase: &str) -> Result<()> {
        if passphrase.is_empty() {
            return Err(Error::Secret("vault passphrase must not be empty".into()));
        }
        if self.path.exists() {
            // Verify before caching the passphrase.
            self.read_map(passphrase)?;
        }
        let mut guard = self
            .passphrase
            .lock()
            .map_err(|_| Error::Secret("vault lock poisoned".into()))?;
        *guard = Some(Zeroizing::new(passphrase.to_owned()));
        Ok(())
    }

    pub fn lock(&self) {
        if let Ok(mut guard) = self.passphrase.lock() {
            *guard = None;
        }
    }

    fn with_passphrase<T>(&self, f: impl FnOnce(&str) -> Result<T>) -> Result<T> {
        let guard = self
            .passphrase
            .lock()
            .map_err(|_| Error::Secret("vault lock poisoned".into()))?;
        match guard.as_ref() {
            Some(passphrase) => f(passphrase.as_str()),
            None => Err(Error::Secret("vault is locked".into())),
        }
    }

    pub fn insert(&self, account: &str, value: &str) -> Result<()> {
        if account.trim().is_empty() {
            return Err(Error::Secret("secret account must not be empty".into()));
        }
        self.with_passphrase(|passphrase| {
            let mut map = self.read_map(passphrase)?;
            map.insert(account.to_owned(), value.to_owned());
            self.write_map(passphrase, &map)
        })
    }

    pub fn get(&self, account: &str) -> Result<Option<String>> {
        self.with_passphrase(|passphrase| {
            let map = self.read_map(passphrase)?;
            Ok(map.get(account).cloned())
        })
    }

    pub fn remove(&self, account: &str) -> Result<()> {
        self.with_passphrase(|passphrase| {
            let mut map = self.read_map(passphrase)?;
            if map.remove(account).is_some() {
                self.write_map(passphrase, &map)?;
            }
            Ok(())
        })
    }

    fn read_map(&self, passphrase: &str) -> Result<BTreeMap<String, String>> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }
        let ciphertext = std::fs::read(&self.path).map_err(|e| Error::io(&self.path, e))?;
        if ciphertext.is_empty() {
            return Ok(BTreeMap::new());
        }
        let decryptor = age::Decryptor::new(&ciphertext[..])
            .map_err(|e| Error::Secret(format!("vault is not a valid age file: {e}")))?;
        let identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_owned()));
        let mut reader = decryptor
            .decrypt(std::iter::once(&identity as &dyn age::Identity))
            .map_err(|_| Error::Secret("could not unlock vault (wrong passphrase?)".into()))?;
        let mut plaintext = String::new();
        reader
            .read_to_string(&mut plaintext)
            .map_err(|e| Error::Secret(format!("could not read vault: {e}")))?;
        serde_json::from_str(&plaintext)
            .map_err(|e| Error::Secret(format!("vault contents are corrupt: {e}")))
    }

    fn write_map(&self, passphrase: &str, map: &BTreeMap<String, String>) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
        }
        let plaintext = serde_json::to_vec(map)?;
        let encryptor =
            age::Encryptor::with_user_passphrase(SecretString::from(passphrase.to_owned()));
        let mut ciphertext = Vec::new();
        {
            let mut writer = encryptor
                .wrap_output(&mut ciphertext)
                .map_err(|e| Error::Secret(format!("could not encrypt vault: {e}")))?;
            writer
                .write_all(&plaintext)
                .map_err(|e| Error::Secret(format!("could not encrypt vault: {e}")))?;
            writer
                .finish()
                .map_err(|e| Error::Secret(format!("could not finalise vault: {e}")))?;
        }

        let temp = self.path.with_extension("age.tmp");
        {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temp).map_err(|e| Error::io(&temp, e))?;
            file.write_all(&ciphertext)
                .map_err(|e| Error::io(&temp, e))?;
            file.sync_all().map_err(|e| Error::io(&temp, e))?;
        }
        std::fs::rename(&temp, &self.path).map_err(|e| Error::io(&self.path, e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_and_reads() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("secrets.age"));
        vault.unlock("hunter2").unwrap();
        vault.insert("a", "one").unwrap();
        vault.insert("b", "two").unwrap();
        assert_eq!(vault.get("a").unwrap().as_deref(), Some("one"));
        vault.remove("a").unwrap();
        assert_eq!(vault.get("a").unwrap(), None);
        assert_eq!(vault.get("b").unwrap().as_deref(), Some("two"));
    }

    #[test]
    fn empty_vault_path_reports_no_secret() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("missing.age"));
        vault.unlock("pass").unwrap();
        assert_eq!(vault.get("none").unwrap(), None);
    }

    #[test]
    fn locked_vault_refuses_operations() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::new(dir.path().join("secrets.age"));
        assert!(vault.is_locked());
        assert!(vault.get("x").is_err());
        vault.unlock("pass").unwrap();
        vault.insert("x", "y").unwrap();
        vault.lock();
        assert!(vault.get("x").is_err());
    }
}
