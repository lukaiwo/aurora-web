// SPDX-License-Identifier: MIT OR Apache-2.0

//! A secret store backed by a `0600` JSON file in the profile folder.
//!
//! The desktop build used the OS credential store (Windows Credential Manager, Keychain, Secret
//! Service) through `torrentplayer-settings::KeyringStore`. A container has no unlockable
//! Secret Service, so the web build keeps the same three secrets (SOCKS5 password, WireGuard
//! keys) in `<config>/secrets.json`, readable only by the account that runs the server. The
//! file is never served, logged, or sent to the browser (the UI only learns which keys are set).

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Mutex;

use torrentplayer_settings::{
    ExposeSecret as _, SecretError, SecretKey, SecretStore, SecretString,
};

/// File-backed secret store.
pub struct FileSecretStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl fmt::Debug for FileSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileSecretStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl FileSecretStore {
    /// Opens (or lazily creates on first write) `config_dir/secrets.json`.
    #[must_use]
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            path: config_dir.join("secrets.json"),
            lock: Mutex::new(()),
        }
    }

    fn read_all(&self) -> Result<HashMap<String, String>, SecretError> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
            Err(error) => {
                tracing::warn!(%error, "could not read secrets.json");
                return Err(SecretError::Refused);
            }
        };
        serde_json::from_str(&text).map_err(|_| {
            tracing::warn!("secrets.json is not valid JSON; treating it as empty");
            SecretError::Refused
        })
    }

    fn write_all(&self, values: &HashMap<String, String>) -> Result<(), SecretError> {
        if let Some(parent) = self.path.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            tracing::warn!(%error, "could not create the config folder for secrets.json");
            return Err(SecretError::Refused);
        }
        let json = serde_json::to_vec(values).map_err(|_| SecretError::Refused)?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&self.path).map_err(|error| {
            tracing::warn!(%error, "could not open secrets.json");
            SecretError::Refused
        })?;
        use std::io::Write as _;
        file.write_all(&json).map_err(|error| {
            tracing::warn!(%error, "could not write secrets.json");
            SecretError::Refused
        })?;
        file.flush().map_err(|error| {
            tracing::warn!(%error, "could not flush secrets.json");
            SecretError::Refused
        })
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl SecretStore for FileSecretStore {
    fn available(&self) -> bool {
        true
    }

    fn set(&self, key: SecretKey, value: &SecretString) -> Result<(), SecretError> {
        let _guard = self.guard();
        let mut all = self.read_all()?;
        all.insert(key.account().to_owned(), value.expose_secret().to_owned());
        self.write_all(&all)
    }

    fn get(&self, key: SecretKey) -> Result<Option<SecretString>, SecretError> {
        let _guard = self.guard();
        let all = self.read_all()?;
        Ok(all.get(key.account()).map(|value| SecretString::from(value.as_str())))
    }

    fn clear(&self, key: SecretKey) -> Result<(), SecretError> {
        let _guard = self.guard();
        let mut all = self.read_all()?;
        if all.remove(key.account()).is_some() {
            self.write_all(&all)?;
        }
        Ok(())
    }
}
