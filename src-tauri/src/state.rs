//! Central application state and playback orchestration.
//!
//! One `AppState` lives in Tauri's managed state (`Arc<AppState>`). It owns
//! the HTTP client, the current connection, persisted settings, the audio
//! engine and the serialized player session (`PlayerInner` behind an async
//! mutex). Every playback command, engine event and background loop takes the
//! player mutex for the duration of its operation, which mirrors the
//! single-threaded coroutine model of the mobile client and guarantees that
//! session updates are applied in order.
//!
//! The webview never sees tokens or makes HTTP requests: it sends commands and
//! listens to `player://state`, `player://position`, `player://track`,
//! `server://status` and `auth://required` events.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock as StdRwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::sync::{watch, Mutex as AsyncMutex};

use crate::api::{
    ApiClient, AppError, EventReply, Health, MixPlayRequest, PlayRequest, PlaybackStatePut,
    QueueAddRequest, RadioAnchor, RadioRequest, SessionReply, TokenRequest, Track,
};
use crate::auth::{clean_token, SecretStore};
use crate::control::{ControlConfig, ControlRuntime};
use crate::engine::{variant_url, AudioEngine, EngineEvent, EngineSnapshot};
use crate::logging;
use crate::media_keys::{MediaCallback, MediaCommand, MediaControl, MediaInfo};
use crate::notify;
use crate::session::{
    advance_action, clamp_position, is_fixed_mode, queue_radio_handoff, AdvanceAction, SessionMeta,
};
use crate::settings::{self, Settings};
use crate::telemetry;

// ---------------------------------------------------------------------------
// Serializable DTOs for commands / events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub current: Option<Track>,
    pub queue: Vec<Track>,
    pub tracks: Option<Vec<Track>>,
    pub session_id: Option<String>,
    pub mode: String,
    pub fixed: bool,
    pub ended: bool,
    pub is_playing: bool,
    pub busy: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub anchor: Option<RadioAnchor>,
    pub station_name: Option<String>,
    pub rating: Option<String>,
    pub error: Option<String>,
    pub maturity: Option<String>,
    pub owned: bool,
    pub engine_available: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PositionEvent {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatusEvent {
    pub online: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuthRequiredEvent {
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AboutInfo {
    pub app_version: String,
    pub bundle_id: String,
    /// CI build number (GitHub Actions run number); 0 for local/dev builds.
    pub build_number: u64,
    /// Short git commit the build was made from ("" when unknown).
    pub build_commit: String,
    /// Compile time in unix seconds (set by build.rs).
    pub build_epoch: u64,
    pub mpv_path: Option<String>,
    pub mpv_version: Option<String>,
    pub mpv_license: String,
    pub mpv_source_url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppStatus {
    pub connected: bool,
    pub server_url: String,
    pub needs_auth: bool,
    pub auth_message: Option<String>,
    pub settings: Settings,
    pub device_expires_at: Option<String>,
    pub device_profile: Option<String>,
    pub username: Option<String>,
    pub about: AboutInfo,
    pub engine_available: bool,
    pub engine_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectReply {
    pub connected: bool,
    pub device_expires_at: Option<String>,
    pub device_profile: Option<String>,
    pub multi_user: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectArgs {
    pub mode: String,
    pub server_url: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub profile_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ConnectionState {
    pub connected: bool,
    pub needs_auth: bool,
    pub auth_message: Option<String>,
    pub server_online: bool,
    pub multi_user: bool,
    pub username: Option<String>,
    pub device_expires_at: Option<String>,
    pub device_profile: Option<String>,
    pub health: Option<Health>,
}

// ---------------------------------------------------------------------------
// Player inner state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureAction {
    ShowError,
    RetryCompatible,
    RetrySame,
    Advance,
    Stop,
}

/// Mirrors the mobile `PlaybackFailures` ladder: one compatible transcode
/// retry for decoder failures, then advance/stop; transient network failures
/// are retried with exponential backoff (up to 8 attempts).
#[derive(Debug, Default)]
struct PlaybackFailures {
    compatible_tried: bool,
    consecutive: u32,
    transient_retries: u32,
    transient_attempt: u32,
}

impl PlaybackFailures {
    const MAX_CONSECUTIVE: u32 = 3;
    const MAX_TRANSIENT_RETRIES: u32 = 8;

    fn failed(&mut self, media_failure: bool, playback_requested: bool) -> FailureAction {
        self.transient_attempt = 0;
        if !playback_requested {
            return FailureAction::ShowError;
        }
        if media_failure {
            if !self.compatible_tried {
                self.compatible_tried = true;
                return FailureAction::RetryCompatible;
            }
            self.consecutive += 1;
            if self.consecutive > Self::MAX_CONSECUTIVE {
                FailureAction::Stop
            } else {
                FailureAction::Advance
            }
        } else {
            if self.transient_retries >= Self::MAX_TRANSIENT_RETRIES {
                return FailureAction::ShowError;
            }
            self.transient_retries += 1;
            self.transient_attempt = self.transient_retries;
            FailureAction::RetrySame
        }
    }

    fn transient_delay(&self) -> Duration {
        let shift = self.transient_attempt.saturating_sub(1).min(4);
        let secs = (1u64 << shift).min(15);
        Duration::from_secs(secs)
    }

    fn new_track(&mut self) {
        self.compatible_tried = false;
        self.transient_retries = 0;
        self.transient_attempt = 0;
    }

    fn playing(&mut self) {
        self.consecutive = 0;
        self.transient_retries = 0;
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Debug, Default)]
struct PlayerInner {
    session: SessionMeta,
    current: Option<Track>,
    ended: bool,
    is_playing: bool,
    busy: bool,
    position: f64,
    duration: f64,
    rating: Option<String>,
    rating_pending: bool,
    error: Option<String>,
    generation: u64,
    restore_seq: u64,
    retry_seq: u64,
    want_playing: bool,
    owns_playback: bool,
    audio_loaded: bool,
    started_reported: bool,
    listened: f64,
    failures: PlaybackFailures,
    sync_unavailable: bool,
    compat_active: bool,
    last_queue_radio_at: Option<Instant>,
    last_tick: Option<Instant>,
}

impl PlayerInner {
    fn reset_content(&mut self) {
        self.session = SessionMeta::default();
        self.current = None;
        self.ended = false;
        self.is_playing = false;
        self.busy = false;
        self.position = 0.0;
        self.duration = 0.0;
        self.rating = None;
        self.rating_pending = false;
        self.error = None;
        self.want_playing = false;
        self.owns_playback = false;
        self.audio_loaded = false;
        self.started_reported = false;
        self.listened = 0.0;
        self.failures.reset();
        self.sync_unavailable = false;
        self.compat_active = false;
        self.last_tick = None;
    }
}

// ---------------------------------------------------------------------------
// Load operations
// ---------------------------------------------------------------------------

enum LoadOp {
    Play(PlayRequest),
    Radio(RadioRequest),
    SessionStart(Option<i64>),
    PlaylistPlay {
        id: i64,
        start_index: Option<i64>,
        start_track_id: Option<i64>,
    },
    PlaylistRadio(i64),
    MixPlay {
        kind: String,
        req: MixPlayRequest,
    },
}

// ---------------------------------------------------------------------------
// AppState
// ---------------------------------------------------------------------------

pub struct AppState {
    pub app: AppHandle,
    pub http: reqwest::Client,
    pub settings_path: PathBuf,
    pub settings: StdMutex<Settings>,
    pub secrets: SecretStore,
    api: StdRwLock<Option<ApiClient>>,
    conn: StdMutex<ConnectionState>,
    engine: Arc<dyn AudioEngine>,
    mpv_path: Option<PathBuf>,
    mpv_version: StdMutex<Option<String>>,
    player: AsyncMutex<PlayerInner>,
    ui: StdRwLock<PlayerState>,
    artwork_cache: StdMutex<HashMap<String, String>>,
    settings_save_gen: Arc<AtomicU64>,
    restore_in_flight: AtomicBool,
    loops_started: AtomicBool,
    shutting_down: AtomicBool,
    media_control: StdMutex<Option<MediaControl>>,
    media_sig: StdMutex<(i64, bool)>,
    control_config: watch::Sender<ControlConfig>,
    control_runtime: StdMutex<ControlRuntime>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        app: AppHandle,
        config_dir: PathBuf,
        settings: Settings,
        secrets: SecretStore,
        engine: Arc<dyn AudioEngine>,
        mpv_path: Option<PathBuf>,
    ) -> Arc<Self> {
        let settings_path = settings::settings_path(&config_dir);
        let http = crate::api::build_http_client();
        let initial_ui = PlayerState {
            current: None,
            queue: Vec::new(),
            tracks: None,
            session_id: None,
            mode: String::new(),
            fixed: false,
            ended: false,
            is_playing: false,
            busy: false,
            position: 0.0,
            duration: 0.0,
            volume: settings.volume,
            muted: settings.muted,
            anchor: None,
            station_name: None,
            rating: None,
            error: None,
            maturity: None,
            owned: false,
            engine_available: engine.available(),
        };
        let control_config = watch::channel(ControlConfig {
            enabled: settings.control_enabled,
            port: settings.control_port,
        })
        .0;
        Arc::new(Self {
            app,
            http,
            settings_path,
            settings: StdMutex::new(settings),
            secrets,
            api: StdRwLock::new(None),
            conn: StdMutex::new(ConnectionState::default()),
            engine,
            mpv_path,
            mpv_version: StdMutex::new(None),
            player: AsyncMutex::new(PlayerInner::default()),
            ui: StdRwLock::new(initial_ui),
            artwork_cache: StdMutex::new(HashMap::new()),
            settings_save_gen: Arc::new(AtomicU64::new(0)),
            restore_in_flight: AtomicBool::new(false),
            loops_started: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
            media_control: StdMutex::new(None),
            media_sig: StdMutex::new((0, false)),
            control_config,
            control_runtime: StdMutex::new(ControlRuntime::default()),
        })
    }

    pub fn settings_snapshot(&self) -> Settings {
        self.settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// A receiver for the control-endpoint config; `control::spawn` uses it to
    /// rebind or stop/start when the Settings screen changes the port or the
    /// enabled flag.
    pub fn control_config_receiver(&self) -> watch::Receiver<ControlConfig> {
        self.control_config.subscribe()
    }

    pub fn set_control_runtime(&self, runtime: ControlRuntime) {
        if let Ok(mut guard) = self.control_runtime.lock() {
            *guard = runtime;
        }
    }

    pub fn control_runtime_snapshot(&self) -> ControlRuntime {
        self.control_runtime
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn player_snapshot(&self) -> PlayerState {
        self.ui.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn set_media_control(&self, control: Option<MediaControl>) {
        if let Ok(mut guard) = self.media_control.lock() {
            *guard = control;
        }
    }

    pub fn store_mpv_version(&self, version: Option<String>) {
        if let Ok(mut guard) = self.mpv_version.lock() {
            *guard = version;
        }
    }

    pub fn mpv_version(&self) -> Option<String> {
        self.mpv_version
            .lock()
            .ok()
            .and_then(|g| g.clone())
    }

    pub fn about(&self) -> AboutInfo {
        AboutInfo {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            bundle_id: "com.thepit.desktop".to_string(),
            build_number: env!("THEPIT_BUILD_NUMBER").parse().unwrap_or(0),
            build_commit: env!("THEPIT_BUILD_COMMIT").to_string(),
            build_epoch: env!("THEPIT_BUILD_EPOCH").parse().unwrap_or(0),
            mpv_path: self
                .mpv_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            mpv_version: self.mpv_version(),
            mpv_license: "GPL-2.0-or-later / LGPL-2.1-or-later (mpv)".to_string(),
            mpv_source_url: "https://github.com/mpv-player/mpv".to_string(),
        }
    }

    pub fn status(&self) -> AppStatus {
        let settings = self.settings_snapshot();
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        AppStatus {
            connected: conn.connected,
            server_url: settings.server_url.clone(),
            needs_auth: conn.needs_auth,
            auth_message: conn.auth_message.clone(),
            settings,
            device_expires_at: conn.device_expires_at.clone(),
            device_profile: conn.device_profile.clone(),
            username: conn.username.clone(),
            about: self.about(),
            engine_available: self.engine.available(),
            engine_name: self.engine.name().to_string(),
        }
    }

    pub fn api_required(&self) -> Result<ApiClient, AppError> {
        let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        if !conn.connected {
            return Err(AppError::auth("not connected"));
        }
        drop(conn);
        let guard = self.api.read().unwrap_or_else(|p| p.into_inner());
        guard
            .clone()
            .ok_or_else(|| AppError::auth("not connected"))
    }

    pub fn cache_artwork(&self, path: &str, data_url: String) {
        if let Ok(mut cache) = self.artwork_cache.lock() {
            if cache.len() > 400 && !cache.contains_key(path) {
                cache.clear();
            }
            cache.insert(path.to_string(), data_url);
        }
    }

    pub fn cached_artwork(&self, path: &str) -> Option<String> {
        self.artwork_cache
            .lock()
            .ok()
            .and_then(|c| c.get(path).cloned())
    }

    // ----- settings -----

    pub async fn update_settings(self: &Arc<Self>, incoming: Settings) -> Result<Settings, AppError> {
        let mut next = incoming;
        {
            let current = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            if next.client_id.trim().is_empty() {
                next.client_id = current.client_id.clone();
            }
            if next.mpv_path.is_none() {
                next.mpv_path = current.mpv_path.clone();
            }
            if next.session_id.is_none() {
                next.session_id = current.session_id.clone();
            }
            if next.device_expires_at.is_none() {
                next.device_expires_at = current.device_expires_at.clone();
            }
            if next.device_profile.is_none() {
                next.device_profile = current.device_profile.clone();
            }
            if next.username.is_none() {
                next.username = current.username.clone();
            }
            if next.last_username.is_none() {
                next.last_username = current.last_username.clone();
            }
        }
        next.sanitize();
        settings::save_settings(&self.settings_path, &next)?;
        {
            let mut guard = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            *guard = next.clone();
        }
        let _ = self.engine.set_volume(next.volume).await;
        let _ = self.engine.set_muted(next.muted).await;
        // Let a running control endpoint rebind / stop / start without a
        // restart. Ignored when no receiver is active (endpoint not spawned);
        // the stored value is picked up on the next subscribe anyway.
        let _ = self.control_config.send(ControlConfig {
            enabled: next.control_enabled,
            port: next.control_port,
        });
        self.publish_settings_changed();
        Ok(next)
    }

    fn publish_settings_changed(&self) {
        let settings = self.settings_snapshot();
        let snapshot = {
            let mut ui = self.ui.write().unwrap_or_else(|p| p.into_inner());
            ui.volume = settings.volume;
            ui.muted = settings.muted;
            ui.clone()
        };
        let _ = self.app.emit("player://state", &snapshot);
    }

    /// Persist settings to disk with a short debounce, off the hot path.
    /// Volume-slider drags call this at up to ~30 Hz, so the file write
    /// must not block the caller: each call schedules a detached write,
    /// and a write only fires if no newer change superseded it.
    fn schedule_settings_save(&self) {
        let gen = self.settings_save_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let gen_cell = Arc::clone(&self.settings_save_gen);
        let copy = self.settings_snapshot();
        let path = self.settings_path.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if gen_cell.load(Ordering::SeqCst) != gen {
                return;
            }
            let _ = tokio::task::spawn_blocking(move || {
                settings::save_settings(&path, &copy)
            })
            .await;
        });
    }

    pub async fn set_volume(&self, volume: f64) -> f64 {
        let v = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        {
            let mut s = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            s.volume = v;
        }
        // Slider fast path: the engine IPC applies the change immediately;
        // the settings disk write is debounced instead of synchronous.
        self.schedule_settings_save();
        let _ = self.engine.set_volume(v).await;
        self.publish_settings_changed();
        v
    }

    pub async fn set_muted(&self, muted: Option<bool>) -> bool {
        let value = match muted {
            Some(m) => m,
            None => !self.settings_snapshot().muted,
        };
        {
            let mut s = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            s.muted = value;
            let copy = s.clone();
            drop(s);
            let _ = settings::save_settings(&self.settings_path, &copy);
        }
        let _ = self.engine.set_muted(value).await;
        self.publish_settings_changed();
        value
    }

    // ----- connection / auth -----

    pub fn mark_auth_required(&self, message: &str) {
        logging::warn("auth", &format!("auth required: {message}"));
        {
            let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
            conn.connected = false;
            conn.needs_auth = true;
            conn.auth_message = Some(message.to_string());
        }
        {
            let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
            *slot = None;
        }
        let _ = self.app.emit(
            "auth://required",
            &AuthRequiredEvent {
                message: Some(message.to_string()),
            },
        );
    }

    fn emit_server_status(&self, online: bool, message: Option<String>) {
        let _ = self.app.emit(
            "server://status",
            &ServerStatusEvent { online, message },
        );
    }

    fn persist_settings_locked_data(&self) {
        let copy = self.settings_snapshot();
        let _ = settings::save_settings(&self.settings_path, &copy);
    }

    pub async fn probe_server(&self, server_url: &str) -> Result<Health, AppError> {
        let url = crate::api::validate_server_url(server_url)?;
        let client = ApiClient::new(url, String::new(), "probe".to_string(), self.http.clone());
        client.health().await
    }

    pub async fn current_health(&self) -> Result<Health, AppError> {
        let settings = self.settings_snapshot();
        let url = crate::api::validate_server_url(&settings.server_url)?;
        let client = ApiClient::new(url, String::new(), settings.client_id, self.http.clone());
        client.health().await
    }

    /// Startup re-authentication using the persisted server URL and token.
    pub async fn startup(self: &Arc<Self>) {
        let settings_now = self.settings_snapshot();
        let url = settings_now.server_url.clone();
        if url.trim().is_empty() {
            self.mark_auth_required("auth.required");
            return;
        }
        let token = self.secrets.get(&url).unwrap_or_default();
        let anon = ApiClient::new(
            url.clone(),
            token.clone(),
            settings_now.client_id.clone(),
            self.http.clone(),
        );
        match anon.health().await {
            Ok(health) => {
                let auth_enabled = health.auth.unwrap_or(false);
                {
                    let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                    conn.server_online = true;
                    conn.health = Some(health.clone());
                }
                if !auth_enabled {
                    let api = anon.with_token(token.clone());
                    let me = api.auth_me().await.ok();
                    {
                        let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
                        *slot = Some(api);
                    }
                    {
                        let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                        conn.connected = true;
                        conn.needs_auth = false;
                        conn.auth_message = None;
                        conn.multi_user = me
                            .as_ref()
                            .and_then(|m| m.multi_user)
                            .unwrap_or(false);
                        conn.username = me
                            .as_ref()
                            .and_then(|m| m.username.clone())
                            .or(settings_now.username.clone());
                        conn.device_expires_at = settings_now.device_expires_at.clone();
                        conn.device_profile = settings_now.device_profile.clone();
                    }
                    self.emit_server_status(true, None);
                    self.restore_if_idle(false);
                } else if token.is_empty() {
                    self.mark_needs_auth_initial("auth.required");
                } else {
                    let api = anon.with_token(token.clone());
                    match api.auth_me().await {
                        Ok(me) if me.ok => {
                            {
                                let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
                                *slot = Some(api);
                            }
                            let s = self.settings_snapshot();
                            {
                                let mut conn =
                                    self.conn.lock().unwrap_or_else(|p| p.into_inner());
                                conn.connected = true;
                                conn.needs_auth = false;
                                conn.auth_message = None;
                                conn.multi_user = me.multi_user.unwrap_or(false);
                                conn.username = me.username.or(s.username.clone());
                                conn.device_expires_at = s.device_expires_at.clone();
                                conn.device_profile = s.device_profile.clone();
                            }
                            self.emit_server_status(true, None);
                            self.restore_if_idle(false);
                        }
                        Ok(_) => self.mark_needs_auth_initial("error.auth"),
                        Err(e) if e.is_auth() => self.mark_needs_auth_initial("error.auth"),
                        Err(e) if e.is_network() => {
                            {
                                let mut slot =
                                    self.api.write().unwrap_or_else(|p| p.into_inner());
                                *slot = Some(api);
                            }
                            let s = self.settings_snapshot();
                            {
                                let mut conn =
                                    self.conn.lock().unwrap_or_else(|p| p.into_inner());
                                conn.connected = true;
                                conn.needs_auth = false;
                                conn.auth_message = None;
                                conn.server_online = false;
                                conn.username = s.username.clone();
                                conn.device_expires_at = s.device_expires_at.clone();
                                conn.device_profile = s.device_profile.clone();
                            }
                            self.emit_server_status(false, Some("error.offline".to_string()));
                        }
                        Err(_) => self.mark_needs_auth_initial("error.auth"),
                    }
                }
            }
            Err(_) => {
                {
                    let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                    conn.server_online = false;
                    conn.health = None;
                }
                if token.is_empty() {
                    self.mark_needs_auth_initial("auth.required");
                } else {
                    let api = anon.with_token(token);
                    {
                        let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
                        *slot = Some(api);
                    }
                    let s = self.settings_snapshot();
                    {
                        let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                        conn.connected = true;
                        conn.needs_auth = false;
                        conn.auth_message = None;
                        conn.server_online = false;
                        conn.username = s.username.clone();
                        conn.device_expires_at = s.device_expires_at.clone();
                        conn.device_profile = s.device_profile.clone();
                    }
                    self.emit_server_status(false, Some("error.offline".to_string()));
                }
            }
        }
    }

    fn mark_needs_auth_initial(&self, message: &str) {
        {
            let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
            conn.connected = false;
            conn.needs_auth = true;
            conn.auth_message = Some(message.to_string());
        }
        {
            let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
            *slot = None;
        }
        let _ = self.app.emit(
            "auth://required",
            &AuthRequiredEvent {
                message: Some(message.to_string()),
            },
        );
    }

    pub async fn connect(
        self: &Arc<Self>,
        args: ConnectArgs,
    ) -> Result<ConnectReply, AppError> {
        let url = crate::api::validate_server_url(&args.server_url)?;
        self.stop_playback(true, None).await;
        let settings_now = self.settings_snapshot();
        let anon = ApiClient::new(
            url.clone(),
            String::new(),
            settings_now.client_id.clone(),
            self.http.clone(),
        );
        let health = anon.health().await?;
        let auth_enabled = health.auth.unwrap_or(false);

        let mut device = None;
        let (token, username, multi_user) = match args.mode.as_str() {
            "token" => {
                let raw = args.token.unwrap_or_default();
                let token = clean_token(&raw)?;
                let probe = anon.with_token(token.clone());
                let me = probe.auth_me().await.ok();
                let me_ok = me.as_ref().map(|m| m.ok).unwrap_or(false);
                if !crate::auth::token_accepted(auth_enabled, me_ok) {
                    return Err(AppError::status("auth", "invalid token", 401));
                }
                let (mu, un) = match me {
                    Some(m) if m.ok => (m.multi_user.unwrap_or(false), m.username),
                    _ => (false, None),
                };
                (token, un, mu)
            }
            "password" => {
                let pwd = args.password.unwrap_or_default();
                if pwd.is_empty() {
                    return Err(AppError::invalid("password is required"));
                }
                let req = TokenRequest {
                    username: None,
                    password: &pwd,
                    device_name: None,
                    profile_id: None,
                };
                let reply = anon.token(&req).await?;
                let token = reply.token.trim().to_string();
                if token.is_empty() {
                    return Err(AppError::status("auth", "server returned an empty token", 401));
                }
                // The legacy single-user token is the configured API token.
                let probe = anon.with_token(token.clone());
                let (mu, un) = match probe.auth_me().await {
                    Ok(me) if me.ok => (me.multi_user.unwrap_or(false), me.username),
                    Ok(_) if !auth_enabled => (false, None),
                    Ok(_) => return Err(AppError::status("auth", "server rejected the token", 401)),
                    Err(e) if e.is_auth() => return Err(e),
                    Err(e) if e.is_network() => return Err(e),
                    Err(_) if !auth_enabled => (false, None),
                    Err(e) => return Err(e),
                };
                device = reply.device;
                (token, un, mu)
            }
            "userpass" => {
                let username_in = args.username.unwrap_or_default().trim().to_string();
                let pwd = args.password.unwrap_or_default();
                if username_in.is_empty() || pwd.is_empty() {
                    return Err(AppError::invalid("username and password are required"));
                }
                let device_name = settings_now.device_name.clone();
                let req = TokenRequest {
                    username: Some(&username_in),
                    password: &pwd,
                    device_name: Some(&device_name),
                    profile_id: args
                        .profile_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                };
                let reply = anon.token(&req).await?;
                let token = reply.token.trim().to_string();
                if token.is_empty() {
                    return Err(AppError::status("auth", "server returned an empty token", 401));
                }
                let probe = anon.with_token(token.clone());
                let me = probe.auth_me().await?;
                if !me.ok {
                    return Err(AppError::status("auth", "server rejected the token", 401));
                }
                let un = me.username.or(Some(username_in));
                device = reply.device;
                (token, un, me.multi_user.unwrap_or(true))
            }
            _ => return Err(AppError::invalid("unknown auth mode")),
        };

        if !token.is_empty() {
            let _ = self.secrets.set(&url, &token);
        }
        let api = anon.with_token(token);
        let device_expires_at = device
            .as_ref()
            .and_then(|d| d.expires_at.clone())
            .filter(|s| !s.trim().is_empty());
        let device_profile = device.as_ref().and_then(|d| {
            let name = d
                .profile_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let id = d
                .profile_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            name.or(id).map(str::to_string)
        });
        {
            let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
            *slot = Some(api);
        }
        {
            let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
            conn.connected = true;
            conn.needs_auth = false;
            conn.auth_message = None;
            conn.server_online = true;
            conn.health = Some(health);
            conn.multi_user = multi_user;
            conn.username = username.clone();
            conn.device_expires_at = device_expires_at.clone();
            conn.device_profile = device_profile.clone();
        }
        {
            let mut s = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            s.server_url = url;
            s.device_expires_at = device_expires_at.clone();
            s.device_profile = device_profile.clone();
            if let Some(u) = &username {
                s.username = Some(u.clone());
                s.last_username = Some(u.clone());
            }
            s.sanitize();
        }
        self.persist_settings_locked_data();
        self.emit_server_status(true, None);
        self.restore_if_idle(false);
        Ok(ConnectReply {
            connected: true,
            device_expires_at,
            device_profile,
            multi_user,
        })
    }

    pub async fn disconnect(self: &Arc<Self>) -> Result<(), AppError> {
        self.stop_playback(true, None).await;
        let url = self.settings_snapshot().server_url;
        if !url.is_empty() {
            self.secrets.delete(&url);
        }
        {
            let mut slot = self.api.write().unwrap_or_else(|p| p.into_inner());
            *slot = None;
        }
        {
            let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
            conn.connected = false;
            conn.needs_auth = false;
            conn.auth_message = None;
            conn.username = None;
            conn.device_expires_at = None;
            conn.device_profile = None;
            conn.multi_user = false;
        }
        Ok(())
    }

    /// Background server monitor: keeps `server://status` accurate, detects
    /// expired tokens and restores idle playback after reconnecting.
    pub async fn monitor_once(self: &Arc<Self>) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let s = self.settings_snapshot();
        if s.server_url.trim().is_empty() {
            return;
        }
        let token = self.secrets.get(&s.server_url).unwrap_or_default();
        let anon = ApiClient::new(
            s.server_url.clone(),
            token.clone(),
            s.client_id.clone(),
            self.http.clone(),
        );
        let health = anon.health().await.ok();
        let was_online = {
            let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
            conn.server_online
        };
        match health {
            Some(health) => {
                let auth_enabled = health.auth.unwrap_or(false);
                {
                    let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                    conn.server_online = true;
                    conn.health = Some(health);
                }
                if !was_online {
                    logging::info("server", "server is online");
                    self.emit_server_status(true, None);
                }
                let (connected, needs_auth) = {
                    let conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                    (conn.connected, conn.needs_auth)
                };
                if connected {
                    if auth_enabled {
                        if let Ok(api) = self.api_required() {
                            match api.auth_me().await {
                                Ok(me) if !me.ok => {
                                    self.mark_auth_required("error.auth");
                                    return;
                                }
                                Err(e) if e.is_auth() => {
                                    self.mark_auth_required("error.auth");
                                    return;
                                }
                                _ => {}
                            }
                        }
                    }
                    if !was_online {
                        self.restore_if_idle(false);
                    }
                } else if !needs_auth {
                    if !token.is_empty() {
                        self.startup().await;
                    } else {
                        self.mark_needs_auth_initial("auth.required");
                    }
                }
            }
            None => {
                let was = {
                    let mut conn = self.conn.lock().unwrap_or_else(|p| p.into_inner());
                    let was = conn.server_online;
                    conn.server_online = false;
                    was
                };
                if was {
                    logging::warn("server", "server is offline");
                    self.emit_server_status(false, Some("error.offline".to_string()));
                }
            }
        }
    }

    // ----- state helpers -----

    fn build_player_state(
        &self,
        inner: &PlayerInner,
        volume: f64,
        muted: bool,
    ) -> PlayerState {
        let display_queue = if inner.session.fixed {
            inner.session.tracks.clone().unwrap_or_default()
        } else {
            inner.session.queue.clone()
        };
        PlayerState {
            current: inner.current.clone(),
            queue: display_queue,
            tracks: if inner.session.fixed {
                inner.session.tracks.clone()
            } else {
                None
            },
            session_id: inner.session.session_id.clone(),
            mode: inner.session.mode.clone(),
            fixed: inner.session.fixed,
            ended: inner.ended,
            is_playing: inner.is_playing,
            busy: inner.busy,
            position: inner.position,
            duration: inner.duration,
            volume,
            muted,
            anchor: inner.session.anchor.clone(),
            station_name: inner.session.name.clone(),
            rating: inner.rating.clone(),
            error: inner.error.clone(),
            maturity: inner.session.maturity.clone(),
            owned: inner.owns_playback,
            engine_available: self.engine.available(),
        }
    }

    fn publish(&self, inner: &PlayerInner, emit_state: bool) -> PlayerState {
        let s = self.settings_snapshot();
        let snapshot = self.build_player_state(inner, s.volume, s.muted);
        {
            let mut ui = self.ui.write().unwrap_or_else(|p| p.into_inner());
            *ui = snapshot.clone();
        }
        if emit_state {
            let _ = self.app.emit("player://state", &snapshot);
        }
        self.update_os(inner);
        snapshot
    }

    fn update_os(&self, inner: &PlayerInner) {
        let key = (
            inner.current.as_ref().map(Track::key).unwrap_or(0),
            inner.is_playing,
        );
        let changed = {
            let mut sig = self.media_sig.lock().unwrap_or_else(|p| p.into_inner());
            if *sig != key {
                *sig = key;
                true
            } else {
                false
            }
        };
        if !changed {
            return;
        }
        let info = MediaInfo {
            available: inner.current.is_some(),
            playing: inner.is_playing,
            title: inner
                .current
                .as_ref()
                .and_then(|t| t.title.clone())
                .unwrap_or_default(),
            artist: inner
                .current
                .as_ref()
                .map(|t| t.artist_display())
                .unwrap_or_default(),
            album: inner
                .current
                .as_ref()
                .and_then(|t| t.album.clone())
                .unwrap_or_default(),
            duration: inner.duration,
            position: inner.position,
        };
        if let Ok(guard) = self.media_control.lock() {
            if let Some(control) = guard.as_ref() {
                control.update(&info);
            }
        }
        let name = crate::display_name(self.settings_snapshot().language.as_deref());
        let tip = match &inner.current {
            Some(t) => {
                let title = t.title.clone().unwrap_or_default();
                let artist = t.artist_display();
                let text = if title.is_empty() {
                    if artist.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} — {artist}")
                    }
                } else if artist.is_empty() {
                    format!("{name} — {title}")
                } else {
                    format!("{name} — {title} — {artist}")
                };
                text.chars().take(120).collect()
            }
            None => name.to_string(),
        };
        crate::tray::update_tooltip(&self.app, &tip);
    }

    fn persist_session_id(&self, session_id: Option<&str>) {
        let mut changed = false;
        {
            let mut s = self.settings.lock().unwrap_or_else(|p| p.into_inner());
            if s.session_id.as_deref() != session_id {
                s.session_id = session_id.map(str::to_string);
                changed = true;
            }
        }
        if changed {
            self.persist_settings_locked_data();
        }
    }

    fn emit_track(&self, track: Option<&Track>) {
        let _ = self.app.emit("player://track", track);
    }

    fn emit_position(&self, inner: &PlayerInner) {
        let _ = self.app.emit(
            "player://position",
            &PositionEvent {
                position: inner.position,
                duration: inner.duration,
                playing: inner.is_playing,
            },
        );
    }

    fn apply_event_reply(&self, inner: &mut PlayerInner, reply: &EventReply) {
        inner.session.apply_event_reply(reply);
        if inner.session.fixed || inner.session.mode != "radio" {
            inner.session.anchor = None;
        }
        self.persist_session_id(inner.session.session_id.as_deref());
    }

    fn apply_queue_snapshot(&self, inner: &mut PlayerInner, reply: &SessionReply) {
        let queue = reply
            .queue
            .iter()
            .cloned()
            .map(Track::normalized)
            .collect::<Vec<_>>();
        let tracks = reply
            .tracks
            .as_ref()
            .map(|list| list.iter().cloned().map(Track::normalized).collect::<Vec<_>>());
        if let Some(id) = reply.session_id.clone().filter(|s| !s.is_empty()) {
            inner.session.session_id = Some(id);
        }
        if let Some(fixed) = reply.fixed {
            inner.session.fixed = fixed;
        }
        if inner.session.fixed {
            if let Some(tracks) = tracks {
                inner.session.tracks = Some(tracks);
            }
        } else {
            inner.session.tracks = None;
        }
        inner.session.queue = queue;
        self.persist_session_id(inner.session.session_id.as_deref());
    }

    // ----- track installation -----

    #[allow(clippy::too_many_arguments)]
    fn install_track(
        &self,
        inner: &mut PlayerInner,
        track: Track,
        position: f64,
        listened: f64,
        resumed: bool,
    ) {
        inner.current = Some(track.clone());
        inner.ended = false;
        inner.busy = false;
        inner.rating = None;
        inner.rating_pending = false;
        inner.error = None;
        inner.failures.new_track();
        inner.owns_playback = false;
        inner.audio_loaded = false;
        inner.compat_active = false;
        inner.listened = if listened.is_finite() && listened >= 0.0 {
            listened
        } else {
            0.0
        };
        inner.started_reported = resumed;
        inner.position = if position.is_finite() && position >= 0.0 {
            position
        } else {
            0.0
        };
        inner.duration = track.duration.unwrap_or(0.0).max(0.0);
        inner.is_playing = false;
        inner.retry_seq = inner.retry_seq.wrapping_add(1);
        inner.last_tick = Some(Instant::now());
        self.publish(inner, true);
        self.emit_track(Some(&track));
        self.emit_position(inner);
        if !resumed {
            let s = self.settings_snapshot();
            if s.notifications {
                let name = crate::display_name(s.language.as_deref());
                notify::notify_track(&self.app, true, &track, name);
            }
        }
    }

    fn engine_snapshot(&self) -> EngineSnapshot {
        self.engine.snapshot()
    }

    fn current_position(&self, inner: &PlayerInner) -> f64 {
        if inner.audio_loaded {
            let snap = self.engine_snapshot();
            if snap.position.is_finite() {
                return clamp_position(snap.position, inner.duration);
            }
        }
        clamp_position(inner.position, inner.duration)
    }

    // ----- engine loading & failures -----

    async fn load_engine(
        &self,
        inner: &PlayerInner,
        start_pos: f64,
        autoplay: bool,
        compatible: bool,
    ) -> Result<(), String> {
        let api = match self.api_required() {
            Ok(api) => api,
            Err(_) => return Err("not_connected".to_string()),
        };
        let Some(track) = inner.current.as_ref() else {
            return Err("no_track".to_string());
        };
        if !self.engine.available() {
            return Err("no_mpv".to_string());
        }
        let path = track.stream_path();
        let base = api
            .absolute_path(&path)
            .map_err(|e| format!("bad_url: {}", e.message))?;
        let url = variant_url(&base, compatible);
        let headers: Vec<(String, String)> = if api.token.is_empty() {
            Vec::new()
        } else {
            vec![("Authorization".to_string(), format!("Bearer {}", api.token))]
        };
        let duration_hint = track.duration.unwrap_or(0.0);
        self.engine
            .load(&url, &headers, start_pos, autoplay, duration_hint)
            .await
    }

    fn is_media_failure(detail: &str) -> bool {
        let d = detail.to_lowercase();
        [
            "format",
            "codec",
            "decode",
            "decoding",
            "demux",
            "parse",
            "parsing",
            "unsupported",
            "media_error",
            "no audio",
        ]
        .iter()
        .any(|needle| d.contains(needle))
    }

    async fn begin_playback(self: &Arc<Self>, inner: &mut PlayerInner, expected_generation: u64) {
        if inner.generation != expected_generation {
            return;
        }
        inner.busy = true;
        inner.error = None;
        self.publish(inner, true);
        if !inner.want_playing {
            inner.busy = false;
            self.publish(inner, true);
            return;
        }
        let mut claimed = self
            .save_remote_state(inner, true, expected_generation, Some(true))
            .await;
        if !claimed && inner.generation == expected_generation && inner.want_playing {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if inner.generation == expected_generation && inner.want_playing {
                claimed = self
                    .save_remote_state(inner, true, expected_generation, Some(true))
                    .await;
            }
        }
        if claimed && inner.generation == expected_generation && inner.want_playing {
            inner.owns_playback = true;
            let pos = inner.position;
            // Fast path: mpv still has this very track loaded (pause →
            // resume). Toggling pause must not re-request the stream —
            // mobile/web players just flip play/pause, and a reload would
            // re-buffer on every resume. If the stream went stale while
            // paused, the failure ladder below still falls back to full
            // reloads (compatible transcode, backoff, advance).
            let can_resume = inner.audio_loaded && inner.current.is_some() && !inner.ended;
            let result = if can_resume {
                self.engine.play().await
            } else {
                self.load_engine(inner, pos, true, false).await
            };
            match result {
                Ok(()) => {
                    inner.audio_loaded = true;
                    inner.is_playing = true;
                    inner.ended = false;
                    if !can_resume {
                        inner.compat_active = false;
                    }
                    inner.failures.playing();
                    inner.last_tick = Some(Instant::now());
                    self.publish(inner, true);
                    if !inner.started_reported {
                        inner.started_reported = true;
                        self.send_simple(inner, "track_start").await;
                    }
                }
                Err(err) => {
                    let delay = self.handle_engine_failure(inner, err).await;
                    self.publish(inner, true);
                    if let Some(delay) = delay {
                        self.spawn_transient_retry(expected_generation, delay);
                    }
                }
            }
        } else if claimed && inner.generation == expected_generation && !inner.want_playing {
            self.save_remote_state(inner, false, expected_generation, Some(false))
                .await;
        }
        if inner.generation == expected_generation {
            inner.busy = false;
            self.publish(inner, true);
        }
    }

    async fn send_simple(self: &Arc<Self>, inner: &mut PlayerInner, kind: &str) {
        let Some(cur) = inner.current.clone() else {
            return;
        };
        let api = match self.api_required() {
            Ok(api) => api,
            Err(_) => return,
        };
        let gen = inner.generation;
        let session_id = inner.session.session_id.clone();
        let req = telemetry::build_event(
            kind,
            &cur,
            session_id.as_deref(),
            &api.client_id,
            inner.position,
            inner.duration,
            inner.listened,
            None,
        );
        match api.event(&req).await {
            Ok(reply) => {
                if inner.generation == gen {
                    self.apply_event_reply(inner, &reply);
                    self.publish(inner, true);
                }
            }
            Err(e) => {
                if inner.generation == gen {
                    if e.is_auth() {
                        self.mark_auth_required("error.auth");
                        inner.error = Some("error.auth".to_string());
                    } else {
                        inner.error = Some("playback.syncFailed".to_string());
                    }
                    self.publish(inner, true);
                }
            }
        }
    }

    async fn save_remote_state(
        self: &Arc<Self>,
        inner: &mut PlayerInner,
        claim: bool,
        expected_generation: u64,
        playing_override: Option<bool>,
    ) -> bool {
        if inner.generation != expected_generation {
            return false;
        }
        let Some(current) = inner.current.clone() else {
            return false;
        };
        if inner.sync_unavailable {
            return true;
        }
        let api = match self.api_required() {
            Ok(api) => api,
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                inner.error = Some("playback.syncFailed".to_string());
                self.publish(inner, true);
                return false;
            }
        };
        let playing = playing_override.unwrap_or(inner.is_playing);
        let position = self.current_position(inner);
        let payload = PlaybackStatePut {
            session_id: inner.session.session_id.clone().unwrap_or_default(),
            track_id: current.key(),
            position_sec: telemetry::safe_secs(position),
            listened_sec: telemetry::safe_secs(inner.listened),
            playing,
            client_id: api.client_id.clone(),
            claim,
        };
        let result = api.playback_state_put(&payload).await;
        if inner.generation != expected_generation {
            return false;
        }
        match result {
            Ok(reply) => {
                if reply.ok == Some(true) {
                    true
                } else {
                    inner.owns_playback = false;
                    inner.generation = inner.generation.wrapping_add(1);
                    inner.want_playing = false;
                    inner.is_playing = false;
                    inner.busy = false;
                    let _ = self.engine.pause().await;
                    inner.error = Some("playback.claimedElsewhere".to_string());
                    self.publish(inner, true);
                    false
                }
            }
            Err(e) => {
                if inner.generation != expected_generation {
                    return false;
                }
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                    inner.error = Some("error.auth".to_string());
                } else if e.status == Some(404) || e.is_not_found() {
                    inner.sync_unavailable = true;
                    return true;
                } else if e.is_network() {
                    inner.error = Some("playback.syncFailed".to_string());
                } else {
                    inner.error = Some("playback.syncFailed".to_string());
                }
                self.publish(inner, true);
                false
            }
        }
    }

    fn spawn_sync_once(self: &Arc<Self>, expected_generation: u64, playing: Option<bool>) {
        let state = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut guard = state.player.lock().await;
            let inner = &mut *guard;
            if inner.generation != expected_generation || inner.current.is_none() {
                return;
            }
            if !inner.owns_playback {
                return;
            }
            let _ = state
                .save_remote_state(inner, false, expected_generation, playing)
                .await;
        });
    }

    fn spawn_transient_retry(self: &Arc<Self>, expected_generation: u64, delay: Duration) {
        let state = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            state.transient_retry_after(expected_generation).await;
        });
    }

    async fn transient_retry_after(self: &Arc<Self>, expected_generation: u64) {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        if inner.generation != expected_generation
            || !inner.want_playing
            || inner.current.is_none()
            || inner.ended
        {
            return;
        }
        inner.retry_seq = inner.retry_seq.wrapping_add(1);
        let pos = inner.position;
        let compatible = inner.compat_active;
        match self.load_engine(inner, pos, true, compatible).await {
            Ok(()) => {
                inner.audio_loaded = true;
                inner.is_playing = true;
                inner.error = None;
                inner.failures.playing();
                inner.last_tick = Some(Instant::now());
                self.publish(inner, true);
            }
            Err(err) => {
                let delay = self.handle_engine_failure(inner, err).await;
                self.publish(inner, true);
                if let Some(d) = delay {
                    if inner.generation == expected_generation {
                        self.spawn_transient_retry(expected_generation, d);
                    }
                }
            }
        }
    }

    /// Returns `Some(delay)` when a transient retry was scheduled.
    async fn handle_engine_failure(
        self: &Arc<Self>,
        inner: &mut PlayerInner,
        mut detail: String,
    ) -> Option<Duration> {
        inner.is_playing = false;
        inner.busy = false;
        if inner.current.is_none() {
            return None;
        }
        logging::warn(
            "playback",
            &format!(
                "engine failure: {detail} (want_playing={}, compat={})",
                inner.want_playing, inner.compat_active
            ),
        );
        if detail.contains("no_mpv") {
            logging::error("playback", "mpv is not available");
            inner.want_playing = false;
            inner.error = Some("playback.noMpv".to_string());
            self.publish(inner, true);
            return None;
        }
        let mut requested = inner.want_playing;
        for _ in 0..6 {
            let media = Self::is_media_failure(&detail);
            let action = inner.failures.failed(media, requested);
            match action {
                FailureAction::ShowError => {
                    logging::error("playback", "giving up: showing playback.failed");
                    inner.error = Some("playback.failed".to_string());
                    self.publish(inner, true);
                    return None;
                }
                FailureAction::RetryCompatible => {
                    logging::info("playback", "retrying with compatible transcode");
                    inner.compat_active = true;
                    let pos = inner.position;
                    match self.load_engine(inner, pos, true, true).await {
                        Ok(()) => {
                            inner.audio_loaded = true;
                            inner.is_playing = true;
                            inner.error = None;
                            inner.failures.playing();
                            inner.last_tick = Some(Instant::now());
                            self.publish(inner, true);
                            return None;
                        }
                        Err(err) => {
                            detail = err;
                            requested = inner.want_playing;
                            continue;
                        }
                    }
                }
                FailureAction::RetrySame => {
                    let delay = inner.failures.transient_delay();
                    logging::warn(
                        "playback",
                        &format!(
                            "transient failure, retry #{} in {:.1}s",
                            inner.failures.transient_retries,
                            delay.as_secs_f64()
                        ),
                    );
                    inner.error = Some("playback.reconnecting".to_string());
                    self.publish(inner, true);
                    return Some(delay);
                }
                FailureAction::Advance => {
                    logging::warn("playback", "skipping unplayable track");
                    let _ = self
                        .report_and_advance_boxed(inner, "track_end", Some("unplayable"))
                        .await;
                    return None;
                }
                FailureAction::Stop => {
                    logging::warn("playback", "stopping: unsupported media");
                    inner.want_playing = false;
                    inner.is_playing = false;
                    let _ = self.engine.pause().await;
                    inner.error = Some("playback.unsupported".to_string());
                    self.publish(inner, true);
                    return None;
                }
            }
        }
        logging::error("playback", "giving up after retries: playback.failed");
        inner.error = Some("playback.failed".to_string());
        self.publish(inner, true);
        None
    }

    // ----- session loading -----

    async fn load_operation_inner(
        self: &Arc<Self>,
        inner: &mut PlayerInner,
        op: LoadOp,
    ) -> Result<(), AppError> {
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        inner.generation = inner.generation.wrapping_add(1);
        let request_generation = inner.generation;
        inner.busy = true;
        inner.error = None;
        self.publish(inner, true);
        let api = match self.api_required() {
            Ok(api) => api,
            Err(e) => {
                inner.busy = false;
                inner.error = Some(error_key(&e));
                self.publish(inner, true);
                return Err(e);
            }
        };
        let result: Result<SessionReply, AppError> = match op {
            LoadOp::Play(req) => api.play(&req).await,
            LoadOp::Radio(req) => api.radio_start(&req).await,
            LoadOp::SessionStart(seed) => api.session_start(seed).await,
            LoadOp::PlaylistPlay {
                id,
                start_index,
                start_track_id,
            } => api.playlist_play(id, start_index, start_track_id).await,
            LoadOp::PlaylistRadio(id) => api.playlist_radio(id).await,
            LoadOp::MixPlay { kind, req } => api.mix_play(&kind, &req).await,
        };
        if inner.generation != request_generation {
            return Ok(());
        }
        match result {
            Ok(reply) => {
                self.apply_load_reply(inner, reply).await;
                Ok(())
            }
            Err(e) => {
                logging::warn("playback", &format!("load failed: {e}"));
                inner.busy = false;
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                inner.error = Some(error_key(&e));
                self.publish(inner, true);
                Err(e)
            }
        }
    }

    fn load_boxed<'a>(
        self: &'a Arc<Self>,
        inner: &'a mut PlayerInner,
        op: LoadOp,
    ) -> Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>> {
        Box::pin(async move { self.load_operation_inner(inner, op).await })
    }

    async fn apply_load_reply(self: &Arc<Self>, inner: &mut PlayerInner, reply: SessionReply) {
        let current = reply
            .current
            .clone()
            .filter(|t| t.key() > 0 && t.is_ready());
        let Some(current) = current else {
            logging::warn("playback", "session reply has no playable track");
            inner.busy = false;
            inner.error = Some("playback.unavailable".to_string());
            self.publish(inner, true);
            return;
        };
        inner.session.apply_session_reply(&reply);
        inner.session.name = reply.name.clone().filter(|s| !s.trim().is_empty());
        inner.session.anchor = if inner.session.fixed || inner.session.mode != "radio" {
            None
        } else {
            reply.anchor.clone()
        };
        inner.ended = false;
        inner.rating = None;
        inner.rating_pending = false;
        inner.busy = false;
        inner.error = None;
        self.persist_session_id(inner.session.session_id.as_deref());
        inner.generation = inner.generation.wrapping_add(1);
        let gen = inner.generation;
        inner.want_playing = true;
        self.install_track(inner, current, 0.0, 0.0, false);
        self.begin_playback(inner, gen).await;
    }

    /// Queue-exhausted radio handoff (web `startQueueRadio` / mobile
    /// `startQueueRadio(cur)`): seed from the finished track — album first,
    /// then artist, then track id — so the just-finished track does not
    /// replay. The 15 s cooldown breaks radio->ended->radio loops on tiny
    /// libraries. Returns false when the cooldown blocked the handoff.
    async fn start_queue_radio_inner(self: &Arc<Self>, inner: &mut PlayerInner, last: &Track) -> bool {
        let now = Instant::now();
        if let Some(prev) = inner.last_queue_radio_at {
            if now.duration_since(prev) < Duration::from_secs(15) {
                return false;
            }
        }
        inner.last_queue_radio_at = Some(now);
        let handoff = queue_radio_handoff(last);
        let req = handoff.into_request(None, None);
        let _ = self.load_boxed(inner, LoadOp::Radio(req)).await;
        true
    }

    // ----- report & advance -----

    fn report_and_advance_boxed<'a>(
        self: &'a Arc<Self>,
        inner: &'a mut PlayerInner,
        kind: &'a str,
        reason: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            self.report_and_advance_inner(inner, kind, reason).await;
        })
    }

    async fn report_and_advance_inner(
        self: &Arc<Self>,
        inner: &mut PlayerInner,
        kind: &str,
        reason: Option<&str>,
    ) {
        let Some(cur) = inner.current.clone() else {
            return;
        };
        if inner.busy {
            return;
        }
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        let request_generation = inner.generation;
        inner.busy = true;
        inner.error = None;
        self.publish(inner, true);
        let save_claim = !inner.owns_playback;
        let saved = self
            .save_remote_state(inner, save_claim, request_generation, None)
            .await;
        if !saved {
            if inner.generation != request_generation {
                return;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            if inner.generation != request_generation {
                return;
            }
            let saved_again = self
                .save_remote_state(inner, !inner.owns_playback, request_generation, None)
                .await;
            if !saved_again {
                if inner.generation == request_generation {
                    inner.busy = false;
                    self.publish(inner, true);
                }
                return;
            }
        }
        if inner.generation != request_generation {
            return;
        }
        inner.owns_playback = true;
        let api = match self.api_required() {
            Ok(api) => api,
            Err(e) => {
                inner.busy = false;
                inner.error = Some(error_key(&e));
                self.publish(inner, true);
                return;
            }
        };
        let event_reason = reason.unwrap_or(if kind == "skip" {
            "skipped"
        } else {
            "completed"
        });
        let req = telemetry::build_event(
            kind,
            &cur,
            inner.session.session_id.as_deref(),
            &api.client_id,
            inner.position,
            inner.duration,
            inner.listened,
            Some(event_reason),
        );
        let reply = match api.event(&req).await {
            Ok(reply) => reply,
            Err(e) => {
                if inner.generation == request_generation {
                    if e.is_auth() {
                        self.mark_auth_required("error.auth");
                        inner.error = Some("error.auth".to_string());
                    } else {
                        inner.error = Some(error_key(&e));
                    }
                    inner.busy = false;
                    self.publish(inner, true);
                }
                return;
            }
        };
        if inner.generation != request_generation {
            return;
        }
        let action = advance_action(&reply, inner.session.fixed, Some(&cur));
        let next_track = reply.next.clone();
        // Pre-stop intent: auto-starting the next thing (radio handoff)
        // must not fight a user who paused — mirrors mobile's
        // `startGate.allows(startTicket)` check.
        let intended = inner.want_playing;
        self.apply_event_reply(inner, &reply);
        self.publish(inner, true);
        match action {
            AdvanceAction::PlayNext => {
                if let Some(next) = next_track {
                    let valid = next.key() > 0 && next.ready.unwrap_or(true);
                    if valid {
                        inner.generation = inner.generation.wrapping_add(1);
                        let next_generation = inner.generation;
                        let start_now = inner.want_playing;
                        self.install_track(inner, next, 0.0, 0.0, false);
                        if start_now {
                            self.begin_playback(inner, next_generation).await;
                        } else {
                            self.publish(inner, true);
                        }
                        return;
                    }
                }
                if inner.generation == request_generation {
                    inner.busy = false;
                    self.publish(inner, true);
                }
                return;
            }
            AdvanceAction::Stop => {
                // Web and mobile keep the music going when a queue runs
                // dry — including a fixed list: the server sends
                // ended:true for those too (queue.go Advance), and both
                // clients seed a radio from the last track (app.js
                // startQueueRadio / mobile startQueueRadio(cur)). The 15 s
                // cooldown inside start_queue_radio_inner breaks
                // radio->ended->radio loops on tiny libraries.
                inner.want_playing = false;
                inner.is_playing = false;
                let _ = self.engine.pause().await;
                inner.ended = true;
                if reply.ended && intended && self.start_queue_radio_inner(inner, &cur).await {
                    inner.want_playing = true;
                    self.publish(inner, true);
                    return;
                }
                if inner.generation == request_generation {
                    inner.busy = false;
                    self.publish(inner, true);
                }
                return;
            }
            AdvanceAction::StartRadio => {
                // Older servers can answer a close with no next and no end
                // flag; mobile starts a bare (unseeded) radio here, also
                // gated on the pre-stop intent.
                if inner.generation == request_generation {
                    inner.busy = false;
                    self.publish(inner, true);
                    if intended {
                        let _ = self
                            .load_boxed(inner, LoadOp::Radio(RadioRequest::default()))
                            .await;
                    }
                }
                return;
            }
            AdvanceAction::KeepCurrent => {}
        }
        if inner.generation == request_generation {
            inner.busy = false;
            self.publish(inner, true);
        }
    }

    // ----- public playback API -----

    pub async fn set_playing(self: &Arc<Self>, playing: bool) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        if !playing {
            inner.want_playing = false;
            if inner.current.is_some() {
                let was_playing = inner.is_playing;
                if inner.audio_loaded {
                    inner.position = self.current_position(inner);
                }
                let _ = self.engine.pause().await;
                inner.is_playing = false;
                inner.last_tick = Some(Instant::now());
                let gen = inner.generation;
                self.publish(inner, true);
                if was_playing || inner.owns_playback {
                    if inner.owns_playback && !inner.sync_unavailable {
                        self.spawn_sync_once(gen, Some(false));
                    }
                }
            }
            return Ok(());
        }
        if inner.busy {
            return Ok(());
        }
        if inner.ended {
            if inner.session.fixed && inner.session.session_id.is_some() {
                self.jump_inner(inner, Some(0), None).await;
            } else if let Some(cur) = inner.current.clone() {
                self.play_track_inner(inner, cur.key()).await;
            }
            return Ok(());
        }
        let Some(_) = inner.current else {
            return Ok(());
        };
        inner.want_playing = true;
        let gen = inner.generation;
        self.begin_playback(inner, gen).await;
        Ok(())
    }

    pub async fn seek_to(self: &Arc<Self>, sec: f64) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        let position = clamp_position(sec, inner.duration);
        if inner.current.is_some() && inner.audio_loaded {
            let _ = self.engine.seek(position).await;
        }
        inner.position = position;
        inner.last_tick = Some(Instant::now());
        let gen = inner.generation;
        let owned = inner.owns_playback;
        self.publish(inner, true);
        self.emit_position(inner);
        if owned && !inner.sync_unavailable {
            self.spawn_sync_once(gen, None);
        }
        Ok(())
    }

    /// Force an immediate state save (the 5 s sync loop also does this).
    pub async fn sync_now(self: &Arc<Self>) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        if inner.current.is_none() || !inner.owns_playback || inner.sync_unavailable {
            return Ok(());
        }
        let gen = inner.generation;
        let _ = self.save_remote_state(inner, false, gen, None).await;
        self.publish(inner, true);
        Ok(())
    }

    /// Clear the last playback error banner state.
    pub async fn dismiss_error(self: &Arc<Self>) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        if inner.error.is_some() {
            inner.error = None;
            self.publish(inner, true);
        }
        Ok(())
    }

    pub async fn skip(self: &Arc<Self>) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.report_and_advance_inner(inner, "skip", None).await;
        Ok(())
    }

    pub async fn previous(self: &Arc<Self>) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let Some(session_id) = inner.session.session_id.clone() else {
            return Ok(());
        };
        if inner.busy {
            return Ok(());
        }
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        let request_generation = inner.generation;
        inner.busy = true;
        inner.error = None;
        self.publish(inner, true);
        let api = match self.api_required() {
            Ok(api) => api,
            Err(e) => {
                inner.busy = false;
                inner.error = Some(error_key(&e));
                self.publish(inner, true);
                return Ok(());
            }
        };
        let result = api.session_back(&session_id).await;
        if inner.generation != request_generation {
            return Ok(());
        }
        match result {
            Ok(reply) => {
                self.apply_queue_snapshot(inner, &reply);
                if let Some(current) = reply
                    .current
                    .clone()
                    .filter(|t| t.key() > 0 && t.is_ready())
                {
                    inner.generation = inner.generation.wrapping_add(1);
                    let gen = inner.generation;
                    let start_now = inner.want_playing;
                    self.install_track(inner, current, 0.0, 0.0, false);
                    if start_now {
                        self.begin_playback(inner, gen).await;
                    } else {
                        self.publish(inner, true);
                    }
                    return Ok(());
                }
                inner.busy = false;
                self.publish(inner, true);
            }
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                inner.error = Some(error_key(&e));
                inner.busy = false;
                self.publish(inner, true);
            }
        }
        Ok(())
    }

    pub async fn rate(self: &Arc<Self>, kind: &str) -> Result<(), AppError> {
        if kind != "like" && kind != "dislike" {
            return Err(AppError::invalid("unknown rating"));
        }
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let Some(session_id) = inner.session.session_id.clone() else {
            return Ok(());
        };
        if inner.rating_pending || inner.rating.as_deref() == Some(kind) {
            return Ok(());
        }
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        let request_generation = inner.generation;
        inner.rating_pending = true;
        self.publish(inner, true);
        let api = match self.api_required() {
            Ok(api) => api,
            Err(e) => {
                inner.rating_pending = false;
                inner.error = Some(error_key(&e));
                self.publish(inner, true);
                return Ok(());
            }
        };
        let Some(current) = inner.current.clone() else {
            inner.rating_pending = false;
            self.publish(inner, true);
            return Ok(());
        };
        let req = telemetry::build_event(
            kind,
            &current,
            Some(&session_id),
            &api.client_id,
            inner.position,
            inner.duration,
            inner.listened,
            None,
        );
        let result = api.event(&req).await;
        if inner.generation != request_generation {
            return Ok(());
        }
        match result {
            Ok(reply) => {
                self.apply_event_reply(inner, &reply);
                inner.rating = Some(reply.rating.clone().unwrap_or_else(|| kind.to_string()));
                inner.rating_pending = false;
                self.publish(inner, true);
            }
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                inner.error = Some(error_key(&e));
                inner.rating_pending = false;
                self.publish(inner, true);
            }
        }
        Ok(())
    }

    async fn play_track_inner(self: &Arc<Self>, inner: &mut PlayerInner, track_id: i64) {
        if inner.ended && inner.session.fixed && inner.session.session_id.is_some() {
            if let Some(tracks) = &inner.session.tracks {
                if let Some(index) = tracks.iter().position(|t| t.key() == track_id) {
                    self.jump_inner(inner, Some(index as i64), None).await;
                    return;
                }
            }
        }
        let req = PlayRequest {
            track_id: Some(track_id),
            ..Default::default()
        };
        let _ = self.load_boxed(inner, LoadOp::Play(req)).await;
    }

    pub async fn play_track(self: &Arc<Self>, track_id: i64) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.play_track_inner(inner, track_id).await;
        Ok(())
    }

    pub async fn play_request(self: &Arc<Self>, req: PlayRequest) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.load_operation_inner(inner, LoadOp::Play(req)).await
    }

    pub async fn session_start(self: &Arc<Self>, seed_track_id: Option<i64>) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.load_operation_inner(inner, LoadOp::SessionStart(seed_track_id))
            .await
    }

    pub async fn radio_start(self: &Arc<Self>, req: RadioRequest) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.load_operation_inner(inner, LoadOp::Radio(req)).await
    }

    pub async fn tune_radio(self: &Arc<Self>, proximity: String) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let Some(session_id) = inner.session.session_id.clone() else {
            return Ok(());
        };
        let has_anchor = inner
            .session
            .anchor
            .as_ref()
            .map(|a| !a.kind.trim().is_empty())
            .unwrap_or(false);
        if !has_anchor {
            return Ok(());
        }
        let req = RadioRequest {
            session_id: Some(session_id),
            proximity: Some(proximity),
            ..Default::default()
        };
        self.load_operation_inner(inner, LoadOp::Radio(req)).await
    }

    pub async fn playlist_play(
        self: &Arc<Self>,
        id: i64,
        start_index: Option<i64>,
        start_track_id: Option<i64>,
    ) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.load_operation_inner(
            inner,
            LoadOp::PlaylistPlay {
                id,
                start_index,
                start_track_id,
            },
        )
        .await
    }

    pub async fn playlist_radio(self: &Arc<Self>, id: i64) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.load_operation_inner(inner, LoadOp::PlaylistRadio(id))
            .await
    }

    pub async fn mix_play(
        self: &Arc<Self>,
        kind: String,
        start_track_id: Option<i64>,
        start_index: Option<i64>,
    ) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let req = MixPlayRequest {
            start_track_id,
            start_index,
        };
        self.load_operation_inner(inner, LoadOp::MixPlay { kind, req })
            .await
    }

    async fn jump_inner(
        self: &Arc<Self>,
        inner: &mut PlayerInner,
        index: Option<i64>,
        track_id: Option<i64>,
    ) {
        let Some(session_id) = inner.session.session_id.clone() else {
            return;
        };
        if inner.busy {
            return;
        }
        inner.restore_seq = inner.restore_seq.wrapping_add(1);
        let request_generation = inner.generation;
        inner.want_playing = true;
        inner.busy = true;
        inner.error = None;
        self.publish(inner, true);
        let api = match self.api_required() {
            Ok(api) => api,
            Err(e) => {
                inner.busy = false;
                inner.error = Some(error_key(&e));
                self.publish(inner, true);
                return;
            }
        };
        let result = api.session_jump(&session_id, index, track_id).await;
        if inner.generation != request_generation {
            return;
        }
        match result {
            Ok(reply) => {
                self.apply_queue_snapshot(inner, &reply);
                if let Some(current) = reply
                    .current
                    .clone()
                    .filter(|t| t.key() > 0 && t.is_ready())
                {
                    inner.generation = inner.generation.wrapping_add(1);
                    let gen = inner.generation;
                    let start_now = inner.want_playing;
                    self.install_track(inner, current, 0.0, 0.0, false);
                    if start_now {
                        self.begin_playback(inner, gen).await;
                    } else {
                        self.publish(inner, true);
                    }
                    return;
                }
                inner.busy = false;
                self.publish(inner, true);
            }
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                inner.error = Some(error_key(&e));
                inner.busy = false;
                self.publish(inner, true);
            }
        }
    }

    pub async fn jump(
        self: &Arc<Self>,
        index: Option<i64>,
        track_id: Option<i64>,
    ) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        self.jump_inner(inner, index, track_id).await;
        Ok(())
    }

    // ----- queue editing -----

    pub async fn queue_add(
        self: &Arc<Self>,
        track_ids: Option<Vec<i64>>,
        track_id: Option<i64>,
        artist: Option<String>,
        album: Option<String>,
        position: String,
    ) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let Some(session_id) = inner.session.session_id.clone() else {
            return Err(AppError::new("no_session", "no active playback session"));
        };
        let api = self.api_required()?;
        let req = QueueAddRequest {
            session_id: session_id.clone(),
            track_id,
            track_ids: track_ids.unwrap_or_default(),
            artist,
            album,
            playlist_id: None,
            position,
        };
        let reply = match api.queue_add(&req).await {
            Ok(r) => r,
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                return Err(e);
            }
        };
        if inner.session.session_id.as_deref() == Some(session_id.as_str()) {
            self.apply_queue_snapshot(inner, &reply);
            self.publish(inner, true);
        }
        Ok(())
    }

    pub async fn queue_remove(self: &Arc<Self>, index: i64) -> Result<(), AppError> {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let Some(session_id) = inner.session.session_id.clone() else {
            return Err(AppError::new("no_session", "no active playback session"));
        };
        let api = self.api_required()?;
        let reply = match api.queue_remove(&session_id, index).await {
            Ok(r) => r,
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                return Err(e);
            }
        };
        if inner.session.session_id.as_deref() == Some(session_id.as_str()) {
            self.apply_queue_snapshot(inner, &reply);
            self.publish(inner, true);
        }
        Ok(())
    }

    // ----- restore / stop / shutdown -----

    pub fn restore_if_idle(self: &Arc<Self>, refresh_paused: bool) {
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        let (seq, generation) = {
            let Ok(guard) = self.player.try_lock() else {
                return;
            };
            let inner = &*guard;
            if inner.busy || inner.want_playing || inner.sync_unavailable {
                return;
            }
            if inner.current.is_some() && !refresh_paused {
                return;
            }
            (inner.restore_seq, inner.generation)
        };
        if self.restore_in_flight.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = self.clone();
        tauri::async_runtime::spawn(async move {
            state
                .restore_task(seq, generation, refresh_paused)
                .await;
            state.restore_in_flight.store(false, Ordering::SeqCst);
        });
    }

    async fn restore_task(
        self: &Arc<Self>,
        seq: u64,
        generation: u64,
        refresh_paused: bool,
    ) {
        let api = match self.api_required() {
            Ok(api) => api,
            Err(_) => return,
        };
        let state_reply = match api.playback_state_get().await {
            Ok(reply) => reply,
            Err(e) => {
                if e.status == Some(404) {
                    let mut guard = self.player.lock().await;
                    let inner = &mut *guard;
                    if inner.restore_seq == seq
                        && inner.generation == generation
                        && !inner.busy
                        && !inner.want_playing
                    {
                        inner.sync_unavailable = true;
                    }
                } else if e.is_auth() {
                    self.mark_auth_required("error.auth");
                } else if !e.is_network() {
                    let mut guard = self.player.lock().await;
                    let inner = &mut *guard;
                    if inner.restore_seq == seq && inner.generation == generation {
                        inner.error = Some("playback.restoreFailed".to_string());
                        self.publish(inner, true);
                    }
                }
                return;
            }
        };
        let Some(saved) = state_reply.state else {
            return;
        };
        if saved.track_id <= 0 || saved.session_id.trim().is_empty() {
            return;
        }
        let session_id = saved.session_id.trim().to_string();
        let now = match api.now(&session_id).await {
            Ok(now) => now,
            Err(e) => {
                if e.is_auth() {
                    self.mark_auth_required("error.auth");
                }
                return;
            }
        };
        let matches = now.session_id.as_deref() == Some(session_id.as_str())
            && now
                .current
                .as_ref()
                .map(|t| t.key() == saved.track_id && t.is_ready())
                .unwrap_or(false);
        if !matches {
            return;
        }
        let Some(track) = now.current.clone() else {
            return;
        };
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        if inner.restore_seq != seq || inner.generation != generation {
            return;
        }
        if inner.busy || inner.want_playing || inner.sync_unavailable {
            return;
        }
        if inner.current.is_some() && !refresh_paused {
            return;
        }
        inner.generation = inner.generation.wrapping_add(1);
        let mode = now.mode.clone().unwrap_or_default();
        let fixed = now
            .fixed
            .unwrap_or_else(|| is_fixed_mode(&mode));
        let tracks = if fixed {
            Some(
                now.tracks
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .map(Track::normalized)
                    .collect(),
            )
        } else {
            None
        };
        inner.session = SessionMeta {
            session_id: now.session_id.clone().or(Some(session_id.clone())),
            mode: mode.clone(),
            fixed,
            name: now.name.clone().filter(|s| !s.trim().is_empty()),
            index: now.index,
            count: now.count,
            anchor: if fixed || mode != "radio" {
                None
            } else {
                now.anchor.clone()
            },
            maturity: now.maturity.clone(),
            tracks,
            queue: now
                .queue
                .iter()
                .cloned()
                .map(Track::normalized)
                .collect(),
        };
        inner.ended = false;
        inner.busy = false;
        inner.error = None;
        inner.rating = None;
        inner.rating_pending = false;
        inner.want_playing = false;
        inner.owns_playback = false;
        self.persist_session_id(inner.session.session_id.as_deref());
        let pos = clamp_position(saved.position_sec, track.duration.unwrap_or(0.0));
        self.install_track(inner, track, pos, saved.listened_sec, true);
        self.publish(inner, true);
        self.emit_position(inner);
    }

    pub async fn stop_playback(self: &Arc<Self>, save_paused: bool, timeout: Option<Duration>) {
        let mut guard = self.player.lock().await;
        let inner = &mut *guard;
        let saved_state: Option<(ApiClient, PlaybackStatePut)> =
            if save_paused && inner.owns_playback && !inner.sync_unavailable {
                match (inner.current.clone(), self.api_required()) {
                    (Some(cur), Ok(api)) => {
                        let pos = self.current_position(inner);
                        Some((
                            api.clone(),
                            PlaybackStatePut {
                                session_id: inner
                                    .session
                                    .session_id
                                    .clone()
                                    .unwrap_or_default(),
                                track_id: cur.key(),
                                position_sec: telemetry::safe_secs(pos),
                                listened_sec: telemetry::safe_secs(inner.listened),
                                playing: false,
                                client_id: api.client_id.clone(),
                                claim: false,
                            },
                        ))
                    }
                    _ => None,
                }
            } else {
                None
            };
        let generation = inner.generation.wrapping_add(1);
        let restore_seq = inner.restore_seq.wrapping_add(1);
        let retry_seq = inner.retry_seq.wrapping_add(1);
        inner.reset_content();
        inner.generation = generation;
        inner.restore_seq = restore_seq;
        inner.retry_seq = retry_seq;
        let _ = self.engine.stop().await;
        if let Some((api, payload)) = saved_state {
            match timeout {
                Some(limit) => {
                    let _ = tokio::time::timeout(limit, api.playback_state_put(&payload)).await;
                }
                None => {
                    tauri::async_runtime::spawn(async move {
                        let _ = api.playback_state_put(&payload).await;
                    });
                }
            }
        }
        self.publish(inner, true);
        self.emit_track(None);
        self.emit_position(inner);
        let _ = self.engine.set_volume(self.settings_snapshot().volume).await;
        let _ = self.engine.set_muted(self.settings_snapshot().muted).await;
    }

    pub async fn shutdown(self: &Arc<Self>) {
        if self.shutting_down.swap(true, Ordering::SeqCst) {
            return;
        }
        // Best-effort save-as-paused before quitting.
        let payload: Option<(ApiClient, PlaybackStatePut)> = {
            let guard = self.player.lock().await;
            let inner = &*guard;
            if inner.owns_playback && !inner.sync_unavailable {
                match (inner.current.clone(), self.api_required()) {
                    (Some(cur), Ok(api)) => {
                        let pos = self.current_position(inner);
                        Some((
                            api.clone(),
                            PlaybackStatePut {
                                session_id: inner
                                    .session
                                    .session_id
                                    .clone()
                                    .unwrap_or_default(),
                                track_id: cur.key(),
                                position_sec: telemetry::safe_secs(pos),
                                listened_sec: telemetry::safe_secs(inner.listened),
                                playing: false,
                                client_id: api.client_id.clone(),
                                claim: false,
                            },
                        ))
                    }
                    _ => None,
                }
            } else {
                None
            }
        };
        if let Some((api, payload)) = payload {
            let _ = tokio::time::timeout(
                Duration::from_millis(1500),
                api.playback_state_put(&payload),
            )
            .await;
        }
        let _ = self.engine.shutdown().await;
        if let Ok(mut guard) = self.media_control.lock() {
            if let Some(control) = guard.take() {
                control.shutdown();
            }
        }
        self.persist_settings_locked_data();
    }

    // ----- background loops -----

    pub fn start_loops(self: &Arc<Self>) {
        if self.loops_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = self.clone();
        tauri::async_runtime::spawn(async move { state.engine_events_loop().await });
        let state = self.clone();
        tauri::async_runtime::spawn(async move { state.tick_loop().await });
        let state = self.clone();
        tauri::async_runtime::spawn(async move { state.progress_loop().await });
        let state = self.clone();
        tauri::async_runtime::spawn(async move { state.sync_loop().await });
        let state = self.clone();
        tauri::async_runtime::spawn(async move { state.monitor_loop().await });
    }

    async fn engine_events_loop(self: Arc<Self>) {
        loop {
            if self.shutting_down.load(Ordering::SeqCst) {
                break;
            }
            while let Some(event) = self.engine.take_event() {
                let mut guard = self.player.lock().await;
                let inner = &mut *guard;
                if inner.current.is_none() {
                    continue;
                }
                match event {
                    EngineEvent::Ended => {
                        if inner.audio_loaded && !inner.busy {
                            self.report_and_advance_inner(inner, "track_end", None)
                                .await;
                        }
                    }
                    EngineEvent::Failed(detail) => {
                        if inner.audio_loaded && !inner.ended {
                            let gen = inner.generation;
                            let delay = self.handle_engine_failure(inner, detail).await;
                            self.publish(inner, true);
                            if let Some(d) = delay {
                                if inner.generation == gen {
                                    self.spawn_transient_retry(gen, d);
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn tick_loop(self: Arc<Self>) {
        let mut last = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if self.shutting_down.load(Ordering::SeqCst) {
                break;
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64().min(2.0);
            last = now;
            let mut guard = self.player.lock().await;
            let inner = &mut *guard;
            if inner.current.is_none() {
                continue;
            }
            let was_playing = inner.is_playing;
            if inner.audio_loaded {
                let snap = self.engine.snapshot();
                if snap.position.is_finite() {
                    inner.position = clamp_position(snap.position, inner.duration);
                }
                if snap.duration.is_finite() && snap.duration > 0.0 {
                    inner.duration = snap.duration;
                }
                let engine_playing = !snap.paused && !snap.idle && !snap.ended;
                inner.is_playing = engine_playing && inner.want_playing;
                if inner.is_playing {
                    if !was_playing {
                        inner.failures.playing();
                    }
                    inner.listened += dt;
                }
                if was_playing && !inner.is_playing && inner.owns_playback && !snap.ended {
                    let gen = inner.generation;
                    if !inner.sync_unavailable {
                        self.spawn_sync_once(gen, Some(false));
                    }
                }
            } else {
                inner.is_playing = false;
            }
            inner.last_tick = Some(now);
            let s = self.settings_snapshot();
            let snapshot = self.build_player_state(inner, s.volume, s.muted);
            {
                let mut ui = self.ui.write().unwrap_or_else(|p| p.into_inner());
                *ui = snapshot.clone();
            }
            if was_playing != inner.is_playing {
                let _ = self.app.emit("player://state", &snapshot);
            }
            self.emit_position(inner);
            self.update_os(inner);
        }
    }

    async fn progress_loop(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs_f64(telemetry::PROGRESS_INTERVAL_SECS)).await;
            if self.shutting_down.load(Ordering::SeqCst) {
                break;
            }
            let mut guard = self.player.lock().await;
            let inner = &mut *guard;
            if inner.current.is_none() || !inner.is_playing || inner.busy {
                continue;
            }
            let Some(cur) = inner.current.clone() else {
                continue;
            };
            let api = match self.api_required() {
                Ok(api) => api,
                Err(_) => continue,
            };
            let req = telemetry::build_event(
                "progress",
                &cur,
                inner.session.session_id.as_deref(),
                &api.client_id,
                inner.position,
                inner.duration,
                inner.listened,
                None,
            );
            let gen = inner.generation;
            if let Ok(reply) = api.event(&req).await {
                if inner.generation == gen {
                    self.apply_event_reply(inner, &reply);
                    self.publish(inner, true);
                }
            }
        }
    }

    async fn sync_loop(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if self.shutting_down.load(Ordering::SeqCst) {
                break;
            }
            let mut guard = self.player.lock().await;
            let inner = &mut *guard;
            if inner.current.is_none()
                || !inner.is_playing
                || !inner.owns_playback
                || inner.sync_unavailable
                || inner.busy
            {
                continue;
            }
            let gen = inner.generation;
            let _ = self.save_remote_state(inner, false, gen, None).await;
            self.publish(inner, true);
        }
    }

    async fn monitor_loop(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            if self.shutting_down.load(Ordering::SeqCst) {
                break;
            }
            self.monitor_once().await;
        }
    }
}

fn error_key(err: &AppError) -> String {
    if err.is_auth() {
        "error.auth".to_string()
    } else if err.is_network() {
        "error.network".to_string()
    } else if err.code == "rate_limited" {
        "error.rateLimited".to_string()
    } else {
        let msg = err.message.trim();
        if msg.is_empty() {
            format!("error.{}", err.code)
        } else {
            msg.to_string()
        }
    }
}

/// Build the media-key callback. Uses a weak reference so the callback does
/// not keep `AppState` alive during shutdown.
pub fn media_callback(state: &Arc<AppState>) -> MediaCallback {
    let weak = Arc::downgrade(state);
    Arc::new(move |cmd: MediaCommand| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        tauri::async_runtime::spawn(async move {
            match cmd {
                MediaCommand::Play => {
                    let _ = state.set_playing(true).await;
                }
                MediaCommand::Pause => {
                    let _ = state.set_playing(false).await;
                }
                MediaCommand::TogglePlayPause => {
                    let playing = state.player_snapshot().is_playing;
                    let _ = state.set_playing(!playing).await;
                }
                MediaCommand::Stop => {
                    let _ = state.set_playing(false).await;
                }
                MediaCommand::Next => {
                    let _ = state.skip().await;
                }
                MediaCommand::Previous => {
                    let _ = state.previous().await;
                }
                MediaCommand::SeekTo(pos) => {
                    let _ = state.seek_to(pos).await;
                }
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_ladder_matches_mobile() {
        let mut f = PlaybackFailures::default();
        // Paused track: never retried, never skipped.
        assert_eq!(
            f.failed(true, false),
            FailureAction::ShowError
        );
        // First media failure: one compatible-transcode retry.
        assert_eq!(f.failed(true, true), FailureAction::RetryCompatible);
        // Then advance up to MAX_CONSECUTIVE, then stop.
        for _ in 0..PlaybackFailures::MAX_CONSECUTIVE {
            assert_eq!(f.failed(true, true), FailureAction::Advance);
        }
        assert_eq!(f.failed(true, true), FailureAction::Stop);
        // A successful playback resets the consecutive counter.
        f.playing();
        assert_eq!(f.failed(true, true), FailureAction::Advance);
        // new_track clears the compatible attempt.
        f.new_track();
        assert_eq!(f.failed(true, true), FailureAction::RetryCompatible);
    }

    #[test]
    fn failures_transient_backoff_schedule() {
        let mut f = PlaybackFailures::default();
        let mut delays = Vec::new();
        for _ in 0..PlaybackFailures::MAX_TRANSIENT_RETRIES {
            assert_eq!(f.failed(false, true), FailureAction::RetrySame);
            delays.push(f.transient_delay().as_secs());
        }
        // Mobile `transientDelayMs`: 1, 2, 4, 8, capped at 15.
        assert_eq!(delays, vec![1, 2, 4, 8, 15, 15, 15, 15]);
        // Retries exhausted: surface the error instead of retrying forever.
        assert_eq!(f.failed(false, true), FailureAction::ShowError);
        // Any failure resets the transient attempt counter first.
        f.reset();
        assert_eq!(f.failed(false, true), FailureAction::RetrySame);
        assert_eq!(f.transient_delay().as_secs(), 1);
    }
}
