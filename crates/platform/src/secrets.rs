use crate::error::{PlatformError, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const KEYRING_SERVICE: &str = "io.aqiro.launcher";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretId {
    GroqApiKey,
    SerpApiKey,
}

impl SecretId {
    pub fn account_name(self) -> &'static str {
        match self {
            Self::GroqApiKey => "groq_api_key",
            Self::SerpApiKey => "serpapi_api_key",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GroqApiKey => "Groq API key",
            Self::SerpApiKey => "SerpAPI key",
        }
    }
}

pub trait SecretStore: Send + Sync {
    fn get_secret(&self, id: SecretId) -> Result<Option<String>>;
    fn set_secret(&self, id: SecretId, value: &str) -> Result<()>;
    fn delete_secret(&self, id: SecretId) -> Result<()>;

    fn has_secret(&self, id: SecretId) -> bool {
        matches!(self.get_secret(id), Ok(Some(v)) if !v.trim().is_empty())
    }
}

/// Secure OS credential store backed by Windows Credential Manager on Windows
/// and FreeDesktop Secret Service on Linux.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsSecretStore;

impl OsSecretStore {
    fn entry(id: SecretId) -> Result<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, id.account_name()).map_err(|err| {
            PlatformError::ActionFailed(format!(
                "failed to access OS credential store for {}: {err}",
                id.label()
            ))
        })
    }
}

impl SecretStore for OsSecretStore {
    fn get_secret(&self, id: SecretId) -> Result<Option<String>> {
        let entry = Self::entry(id)?;
        match entry.get_password() {
            Ok(secret) if secret.trim().is_empty() => Ok(None),
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(PlatformError::ActionFailed(format!(
                "failed to read {} from OS keyring: {err}",
                id.label()
            ))),
        }
    }

    fn set_secret(&self, id: SecretId, value: &str) -> Result<()> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(PlatformError::ActionFailed(format!(
                "{} cannot be empty",
                id.label()
            )));
        }
        let entry = Self::entry(id)?;
        entry.set_password(trimmed).map_err(|err| {
            PlatformError::ActionFailed(format!(
                "failed to save {} in OS keyring: {err}",
                id.label()
            ))
        })
    }

    fn delete_secret(&self, id: SecretId) -> Result<()> {
        let entry = Self::entry(id)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(PlatformError::ActionFailed(format!(
                "failed to remove {} from OS keyring: {err}",
                id.label()
            ))),
        }
    }
}

/// In-memory secret store for deterministic automated tests.
#[derive(Debug, Default, Clone)]
pub struct MemorySecretStore {
    inner: Arc<Mutex<HashMap<SecretId, String>>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn get_secret(&self, id: SecretId) -> Result<Option<String>> {
        let guard = self.inner.lock().expect("memory secret store poisoned");
        Ok(guard.get(&id).cloned())
    }

    fn set_secret(&self, id: SecretId, value: &str) -> Result<()> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(PlatformError::ActionFailed(format!(
                "{} cannot be empty",
                id.label()
            )));
        }
        let mut guard = self.inner.lock().expect("memory secret store poisoned");
        guard.insert(id, trimmed.to_string());
        Ok(())
    }

    fn delete_secret(&self, id: SecretId) -> Result<()> {
        let mut guard = self.inner.lock().expect("memory secret store poisoned");
        guard.remove(&id);
        Ok(())
    }
}

pub fn mask_secret_preview(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return "Not configured".to_string();
    }
    let count = trimmed.chars().count();
    if count <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = trimmed.chars().take(4).collect();
    let suffix: String = trimmed.chars().skip(count - 4).collect();
    format!("{prefix}••••{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_secret_store_crud_and_masking() {
        let store = MemorySecretStore::new();
        assert!(!store.has_secret(SecretId::GroqApiKey));

        store
            .set_secret(SecretId::GroqApiKey, "  gsk_secret_1234567890abcd  ")
            .expect("set secret");
        assert!(store.has_secret(SecretId::GroqApiKey));
        assert_eq!(
            store.get_secret(SecretId::GroqApiKey).expect("get"),
            Some("gsk_secret_1234567890abcd".to_string())
        );

        let masked = mask_secret_preview("gsk_secret_1234567890abcd");
        assert_eq!(masked, "gsk_••••abcd");
        assert!(!masked.contains("1234567890"));

        store.delete_secret(SecretId::GroqApiKey).expect("delete");
        assert!(!store.has_secret(SecretId::GroqApiKey));
    }
}
