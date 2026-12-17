//! Storing API keys safely.
//!
//! Keys live in the Windows Credential Manager (through the `keyring` crate) and nowhere
//! else: not in files, not in logs, never sent to the web view. The rest of the app only sees
//! the [`SecretStore`] trait, so tests use an in-memory store.

use secrecy::SecretString;

/// Service name under which BlueDive's entries appear in the Credential Manager.
const SERVICE: &str = "BlueDive";

/// Why a secret operation failed. Messages never include the secret itself.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("could not use the Windows Credential Manager: {0}")]
    Store(String),
    #[error("the API key is empty")]
    Empty,
}

/// A place to keep one secret per provider (for example `"gemini"`).
pub trait SecretStore: Send + Sync {
    /// Returns the key for `provider`, or `None` if none is saved.
    fn get(&self, provider: &str) -> Result<Option<SecretString>, SecretError>;
    /// Saves (or replaces) the key for `provider`.
    fn set(&self, provider: &str, key: &str) -> Result<(), SecretError>;
    /// Removes the key for `provider`. Removing a missing key is not an error.
    fn delete(&self, provider: &str) -> Result<(), SecretError>;
}

/// The real store: Windows Credential Manager.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringStore;

fn store_error(error: keyring::Error) -> SecretError {
    SecretError::Store(error.to_string())
}

impl SecretStore for KeyringStore {
    fn get(&self, provider: &str) -> Result<Option<SecretString>, SecretError> {
        let entry = keyring::Entry::new(SERVICE, provider).map_err(store_error)?;
        match entry.get_password() {
            Ok(password) => Ok(Some(SecretString::from(password))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(other) => Err(store_error(other)),
        }
    }

    fn set(&self, provider: &str, key: &str) -> Result<(), SecretError> {
        let key = key.trim();
        if key.is_empty() {
            return Err(SecretError::Empty);
        }
        let entry = keyring::Entry::new(SERVICE, provider).map_err(store_error)?;
        entry.set_password(key).map_err(store_error)
    }

    fn delete(&self, provider: &str) -> Result<(), SecretError> {
        let entry = keyring::Entry::new(SERVICE, provider).map_err(store_error)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(other) => Err(store_error(other)),
        }
    }
}

#[cfg(test)]
pub use memory::MemoryStore;

#[cfg(test)]
mod memory {
    use super::*;
    use secrecy::ExposeSecret;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory store for tests.
    #[derive(Debug, Default)]
    pub struct MemoryStore {
        keys: Mutex<HashMap<String, String>>,
    }

    impl SecretStore for MemoryStore {
        fn get(&self, provider: &str) -> Result<Option<SecretString>, SecretError> {
            let keys = self.keys.lock().unwrap();
            Ok(keys.get(provider).cloned().map(SecretString::from))
        }

        fn set(&self, provider: &str, key: &str) -> Result<(), SecretError> {
            if key.trim().is_empty() {
                return Err(SecretError::Empty);
            }
            self.keys
                .lock()
                .unwrap()
                .insert(provider.to_string(), key.trim().to_string());
            Ok(())
        }

        fn delete(&self, provider: &str) -> Result<(), SecretError> {
            self.keys.lock().unwrap().remove(provider);
            Ok(())
        }
    }

    #[test]
    fn set_then_get_returns_the_trimmed_key() {
        let store = MemoryStore::default();
        store.set("gemini", "  abc  ").unwrap();
        assert_eq!(store.get("gemini").unwrap().unwrap().expose_secret(), "abc");
    }

    #[test]
    fn missing_key_is_none_and_delete_is_idempotent() {
        let store = MemoryStore::default();
        assert!(store.get("gemini").unwrap().is_none());
        store.delete("gemini").unwrap();
    }

    #[test]
    fn empty_key_is_rejected() {
        let store = MemoryStore::default();
        assert!(matches!(
            store.set("gemini", "   "),
            Err(SecretError::Empty)
        ));
    }

    /// Talks to the real Windows Credential Manager, so it is skipped by default.
    #[test]
    #[ignore = "uses the real Windows Credential Manager"]
    fn real_keyring_roundtrip() {
        let store = KeyringStore;
        store.set("bluedive-test", "secret-value").unwrap();
        assert_eq!(
            store.get("bluedive-test").unwrap().unwrap().expose_secret(),
            "secret-value"
        );
        store.delete("bluedive-test").unwrap();
        assert!(store.get("bluedive-test").unwrap().is_none());
    }
}
