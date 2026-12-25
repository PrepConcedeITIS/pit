//! Secret storage for Bearer tokens.
//!
//! Primary backend is the OS keyring (`keyring` crate: Windows Credential
//! Manager, macOS Keychain, Linux Secret Service) under service `ThePit`.
//! If the keyring is unavailable (headless Linux, missing secret service) we
//! fall back to a 0600 JSON file in the app config directory. Tokens never
//! enter the webview.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::api::AppError;

pub const KEYRING_SERVICE: &str = "ThePit";

#[derive(Debug, Clone)]
pub struct SecretStore {
    pub service: String,
    pub fallback_path: PathBuf,
    use_keyring: bool,
}

impl SecretStore {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            service: KEYRING_SERVICE.to_string(),
            fallback_path: config_dir.join("secrets.json"),
            use_keyring: true,
        }
    }

    /// Test/headless helper: never touches the OS keyring.
    #[cfg(test)]
    pub fn file_only(fallback_path: PathBuf) -> Self {
        Self {
            service: KEYRING_SERVICE.to_string(),
            fallback_path,
            use_keyring: false,
        }
    }

    fn read_fallback(&self) -> BTreeMap<String, String> {
        match fs::read(&self.fallback_path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) => BTreeMap::new(),
        }
    }

    fn write_fallback(&self, map: &BTreeMap<String, String>) -> Result<(), AppError> {
        if let Some(parent) = self.fallback_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| AppError::internal(format!("secret dir: {e}")))?;
        }
        let bytes = serde_json::to_vec_pretty(map).map_err(AppError::from)?;
        let tmp = self.fallback_path.with_extension("json.tmp");
        fs::write(&tmp, &bytes).map_err(|e| AppError::internal(format!("secret file: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        if self.fallback_path.exists() {
            let _ = fs::remove_file(&self.fallback_path);
        }
        fs::rename(&tmp, &self.fallback_path)
            .map_err(|e| AppError::internal(format!("secret file: {e}")))?;
        Ok(())
    }

    pub fn get(&self, account: &str) -> Option<String> {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(&self.service, account) {
                if let Ok(secret) = entry.get_password() {
                    if !secret.is_empty() {
                        return Some(secret);
                    }
                }
            }
        }
        self.read_fallback()
            .get(account)
            .filter(|s| !s.is_empty())
            .cloned()
    }

    pub fn set(&self, account: &str, secret: &str) -> Result<(), AppError> {
        let mut stored_in_keyring = false;
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(&self.service, account) {
                stored_in_keyring = entry.set_password(secret).is_ok();
            }
        }
        let mut map = self.read_fallback();
        if stored_in_keyring {
            if map.remove(account).is_some() {
                let _ = self.write_fallback(&map);
            }
            return Ok(());
        }
        map.insert(account.to_string(), secret.to_string());
        self.write_fallback(&map)
    }

    pub fn delete(&self, account: &str) {
        if self.use_keyring {
            if let Ok(entry) = keyring::Entry::new(&self.service, account) {
                let _ = entry.delete_credential();
            }
        }
        let mut map = self.read_fallback();
        if map.remove(account).is_some() {
            let _ = self.write_fallback(&map);
        }
    }
}

/// Normalize a pasted token: trim surrounding whitespace and reject embedded
/// control characters (which would break HTTP header parsing).
pub fn clean_token(raw: &str) -> Result<String, AppError> {
    let token = raw.trim();
    if token.is_empty() {
        return Err(AppError::invalid("token is required"));
    }
    if token.chars().any(|c| c.is_control()) {
        return Err(AppError::invalid("token contains control characters"));
    }
    Ok(token.to_string())
}

// Token exchange bodies are built by commands.rs via ApiClient::token.

/// Parse `/api/health` and `/api/auth/me` answers to decide whether a token is
/// accepted. A Bearer token is valid when `/api/auth/me` returns `ok: true`.
/// When the server runs without authentication (`auth: false`), an empty token
/// is acceptable and `/api/auth/me` may answer `ok: false` without a header.
pub fn token_accepted(health_auth_required: bool, me_ok: bool) -> bool {
    if health_auth_required {
        me_ok
    } else {
        // Anonymous server: a supplied token is still fine, even if ignored.
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn file_fallback_roundtrip() {
        let path = std::env::temp_dir().join(format!("thepit-secrets-{}.json", Uuid::new_v4()));
        let store = SecretStore::file_only(path.clone());
        assert_eq!(store.get("http://127.0.0.1:8787"), None);
        store.set("http://127.0.0.1:8787", "tok-1").unwrap();
        assert_eq!(
            store.get("http://127.0.0.1:8787").as_deref(),
            Some("tok-1")
        );
        store.set("http://127.0.0.1:8787", "tok-2").unwrap();
        assert_eq!(
            store.get("http://127.0.0.1:8787").as_deref(),
            Some("tok-2")
        );
        store.delete("http://127.0.0.1:8787");
        assert_eq!(store.get("http://127.0.0.1:8787"), None);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn clean_token_validation() {
        assert_eq!(clean_token("  abc  ").unwrap(), "abc");
        assert!(clean_token("   ").is_err());
        assert!(clean_token("abc\r\ndef").is_err());
    }

    #[test]
    fn token_acceptance_rules() {
        assert!(token_accepted(true, true));
        assert!(!token_accepted(true, false));
        assert!(token_accepted(false, false));
    }
}
