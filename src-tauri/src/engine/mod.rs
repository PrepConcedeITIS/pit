//! Audio engine abstraction. The default implementation drives an `mpv`
//! subprocess over its JSON IPC socket (`engine/mpv.rs`); the trait isolates
//! playback so a pure-Rust engine could be swapped in later.

pub mod mpv;
pub mod mpv_ipc;
pub mod resolve;

use async_trait::async_trait;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EngineSnapshot {
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub idle: bool,
    /// True once the current file reached EOF (or was stopped) and no new file
    /// has been loaded since.
    pub ended: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    /// The current file finished playing naturally.
    Ended,
    /// mpv reported a playback error for the current file.
    Failed(String),
}

#[async_trait]
pub trait AudioEngine: Send + Sync {
    fn name(&self) -> &'static str;
    fn available(&self) -> bool;

    /// Load a stream URL with HTTP headers (Bearer token) and start at
    /// `start_pos` seconds. `duration_hint` seeds the UI duration until mpv
    /// reports the real value.
    async fn load(
        &self,
        url: &str,
        headers: &[(String, String)],
        start_pos: f64,
        autoplay: bool,
        duration_hint: f64,
    ) -> Result<(), String>;

    async fn play(&self) -> Result<(), String>;
    async fn pause(&self) -> Result<(), String>;
    async fn seek(&self, pos: f64) -> Result<(), String>;
    async fn stop(&self) -> Result<(), String>;
    /// Volume in 0.0..=1.0.
    async fn set_volume(&self, volume: f64) -> Result<(), String>;
    async fn set_muted(&self, muted: bool) -> Result<(), String>;
    /// Seed the initial volume/mute (e.g. from saved settings) before the
    /// engine process exists. `ensure_started` applies these on spawn, so
    /// playback starts at the user's saved level instead of an engine
    /// default. Synchronous on purpose: called during bootstrap.
    fn prime_audio(&self, _volume: f64, _muted: bool) {}
    fn snapshot(&self) -> EngineSnapshot;
    fn take_event(&self) -> Option<EngineEvent>;
    async fn shutdown(&self);
}

/// Engine used when mpv is not installed: the app still browses the library,
/// but playback commands fail with the `no_mpv` error code.
pub struct NullEngine;

#[async_trait]
impl AudioEngine for NullEngine {
    fn name(&self) -> &'static str {
        "none"
    }
    fn available(&self) -> bool {
        false
    }
    async fn load(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _start_pos: f64,
        _autoplay: bool,
        _duration_hint: f64,
    ) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    async fn play(&self) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    async fn pause(&self) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    async fn seek(&self, _pos: f64) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    async fn stop(&self) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    async fn set_volume(&self, _volume: f64) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    async fn set_muted(&self, _muted: bool) -> Result<(), String> {
        Err("no_mpv".to_string())
    }
    fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            idle: true,
            paused: true,
            ..Default::default()
        }
    }
    fn take_event(&self) -> Option<EngineEvent> {
        None
    }
    async fn shutdown(&self) {}
}

/// Pure helper shared by playback tests: choose the stream variant URL after
/// an engine failure (first retry same URL, then the compatible MP3 transcode).
pub fn variant_url(base_url: &str, compatible: bool) -> String {
    if compatible {
        if base_url.contains('?') {
            format!("{base_url}&q=mp3")
        } else {
            format!("{base_url}?q=mp3")
        }
    } else {
        base_url.to_string()
    }
}
