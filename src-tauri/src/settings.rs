//! Persisted app settings (`settings.json` in the app config directory).
//! Secrets never live here — only the OS keyring (or its file fallback) holds
//! tokens.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::AppError;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CloseBehavior {
    Tray,
    Quit,
}

impl Default for CloseBehavior {
    fn default() -> Self {
        CloseBehavior::Tray
    }
}

/// Default loopback port for the control endpoint; mirrors
/// `crate::control::DEFAULT_CONTROL_PORT`.
const DEFAULT_CONTROL_PORT: u16 = 8791;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub server_url: String,
    pub device_name: String,
    pub close_behavior: CloseBehavior,
    pub notifications: bool,
    pub language: Option<String>,
    pub volume: f64,
    pub muted: bool,
    pub client_id: String,
    pub session_id: Option<String>,
    pub last_username: Option<String>,
    pub mpv_path: Option<String>,
    pub device_expires_at: Option<String>,
    pub device_profile: Option<String>,
    pub username: Option<String>,
    /// Port the localhost control endpoint listens on (see `control.rs`).
    pub control_port: u16,
    /// Whether the localhost control endpoint is enabled.
    pub control_enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server_url: "http://127.0.0.1:8787".to_string(),
            device_name: "The Pit".to_string(),
            close_behavior: CloseBehavior::Tray,
            notifications: true,
            language: None,
            volume: 0.8,
            muted: false,
            client_id: Uuid::new_v4().to_string(),
            session_id: None,
            last_username: None,
            mpv_path: None,
            device_expires_at: None,
            device_profile: None,
            username: None,
            control_port: DEFAULT_CONTROL_PORT,
            control_enabled: true,
        }
    }
}

impl Settings {
    /// Clamp/normalize values after loading or before saving.
    pub fn sanitize(&mut self) {
        self.server_url = self.server_url.trim().trim_end_matches('/').to_string();
        if self.server_url.is_empty() {
            self.server_url = "http://127.0.0.1:8787".to_string();
        }
        if self.device_name.trim().is_empty() {
            self.device_name = "The Pit".to_string();
        }
        self.device_name = self.device_name.trim().chars().take(80).collect();
        if !self.volume.is_finite() {
            self.volume = 0.8;
        }
        self.volume = self.volume.clamp(0.0, 1.0);
        if self.client_id.trim().is_empty() {
            self.client_id = Uuid::new_v4().to_string();
        }
        if let Some(lang) = &self.language {
            if lang != "en" && lang != "ru" {
                self.language = None;
            }
        }
        // Port 0 would ask the OS for an ephemeral port; keep a real one.
        if self.control_port == 0 {
            self.control_port = DEFAULT_CONTROL_PORT;
        }
    }
}

pub fn settings_path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

pub fn load_settings(path: &Path) -> Settings {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Settings>(&bytes) {
            Ok(mut s) => {
                s.sanitize();
                s
            }
            Err(_) => {
                let mut s = Settings::default();
                s.sanitize();
                s
            }
        },
        Err(_) => {
            let mut s = Settings::default();
            s.sanitize();
            s
        }
    }
}

pub fn save_settings(path: &Path, settings: &Settings) -> Result<(), AppError> {
    let mut clean = settings.clone();
    clean.sanitize();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::internal(format!("config dir: {e}")))?;
    }
    let bytes = serde_json::to_vec_pretty(&clean).map_err(AppError::from)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes).map_err(|e| AppError::internal(format!("write settings: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    if path.exists() {
        // Windows rename does not replace existing files.
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| AppError::internal(format!("save settings: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_clamp() {
        let dir = std::env::temp_dir().join(format!("thepit-settings-test-{}", Uuid::new_v4()));
        let path = settings_path(&dir);
        let mut s = Settings::default();
        s.server_url = "http://127.0.0.1:8787/".into();
        s.volume = 4.0;
        s.language = Some("de".into());
        s.close_behavior = CloseBehavior::Quit;
        s.session_id = Some("sess-1".into());
        s.control_port = 9100;
        s.control_enabled = false;
        save_settings(&path, &s).unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.server_url, "http://127.0.0.1:8787");
        assert_eq!(loaded.volume, 1.0);
        assert_eq!(loaded.language, None);
        assert_eq!(loaded.close_behavior, CloseBehavior::Quit);
        assert_eq!(loaded.session_id.as_deref(), Some("sess-1"));
        assert_eq!(loaded.client_id, s.client_id);
        assert_eq!(loaded.control_port, 9100);
        assert_eq!(loaded.control_enabled, false);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_gives_defaults_with_client_id() {
        let path = std::env::temp_dir().join(format!("nope-{}.json", Uuid::new_v4()));
        let s = load_settings(&path);
        assert!(!s.client_id.is_empty());
        assert_eq!(s.server_url, "http://127.0.0.1:8787");
        assert_eq!(s.close_behavior, CloseBehavior::Tray);
        assert_eq!(s.control_port, DEFAULT_CONTROL_PORT);
        assert!(s.control_enabled);
    }

    #[test]
    fn old_settings_without_control_fields_load_with_defaults() {
        // A settings.json written before the control endpoint existed has no
        // control_* keys; #[serde(default)] must fill them in.
        let dir = std::env::temp_dir().join(format!("thepit-legacy-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = settings_path(&dir);
        fs::write(
            &path,
            br#"{"server_url":"http://127.0.0.1:8787","device_name":"Old","client_id":"c1"}"#,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.control_port, DEFAULT_CONTROL_PORT);
        assert!(loaded.control_enabled);
        assert_eq!(loaded.client_id, "c1");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn control_port_zero_falls_back_to_default() {
        let mut s = Settings::default();
        s.control_port = 0;
        s.sanitize();
        assert_eq!(s.control_port, DEFAULT_CONTROL_PORT);
    }
}