//! OS media-key and now-playing integration.
//!
//! - Windows: System Media Transport Controls (SMTC) through the
//!   `ISystemMediaTransportControlsInterop` WinRT interface bound to the main
//!   window handle (hardware media keys, lock screen / action center card).
//! - Linux: MPRIS (`org.mpris.MediaPlayer2.thepit` on the session bus).
//! - macOS: `MPRemoteCommandCenter` + `MPNowPlayingInfoCenter`.
//!
//! Every backend is fail-soft: if the OS integration cannot be initialised
//! (headless session, missing interfaces) the app still works and keyboard
//! shortcuts / tray controls remain available.

use std::sync::Arc;

/// A command coming from the OS (media keys, lock screen buttons, MPRIS
/// clients, macOS remote command center).
#[derive(Debug, Clone, Copy, PartialEq)]
// `TogglePlayPause`/`SeekTo` are only dispatched by the Linux (MPRIS) and
// macOS (remote command center) backends; Windows SMTC has discrete
// Play/Pause buttons.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos")),
    allow(dead_code)
)]
pub enum MediaCommand {
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Next,
    Previous,
    SeekTo(f64),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    pub available: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub position: f64,
}

pub type MediaCallback = Arc<dyn Fn(MediaCommand) + Send + Sync>;

#[cfg(target_os = "windows")]
mod win;
#[cfg(target_os = "windows")]
pub use win::MediaControl;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::MediaControl;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::MediaControl;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub struct MediaControl;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
impl MediaControl {
    pub fn init(_app: &tauri::AppHandle, _callback: MediaCallback) -> Option<Self> {
        None
    }
    pub fn update(&self, _info: &MediaInfo) {}
    pub fn shutdown(&self) {}
}

/// Shared cross-platform info slot used by the Linux and macOS backends.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) struct SharedInfo {
    info: std::sync::Mutex<MediaInfo>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl SharedInfo {
    pub(crate) fn new() -> Self {
        Self {
            info: std::sync::Mutex::new(MediaInfo::default()),
        }
    }
    pub(crate) fn set(&self, info: MediaInfo) {
        if let Ok(mut guard) = self.info.lock() {
            *guard = info;
        }
    }
    pub(crate) fn get(&self) -> MediaInfo {
        self.info.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
#[allow(dead_code)]
pub(crate) struct SharedInfo;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
#[allow(dead_code)]
impl SharedInfo {
    pub(crate) fn new() -> Self {
        Self
    }
    pub(crate) fn set(&self, _info: MediaInfo) {}
    pub(crate) fn get(&self) -> MediaInfo {
        MediaInfo::default()
    }
}
