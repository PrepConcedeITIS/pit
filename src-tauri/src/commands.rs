//! Tauri commands: the only bridge between the webview and the Rust core.
//!
//! Rules (see PLAN.md §4):
//! - The webview never talks to the server directly; every request goes
//!   through these commands and the typed `ApiClient`.
//! - Tokens never leave Rust: commands return data, never credentials.
//! - JS arguments are camelCase; struct arguments use
//!   `#[serde(rename_all = "camelCase")]`.
//! - Errors are `AppError` (`{code, message, status}`), which the frontend
//!   maps to localized text.

use std::sync::Arc;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::api::{
    AppError, ArtistsReply, AlbumsReply, FavoriteRecommendations, FavoriteReply,
    FavoriteToggleRequest, FavoritesReply, Health, HistoryReply, JobReply, LaterReply, LibraryPage,
    MixTracks, MixesReply, OkReply, PlaybackStateReply, Playlist, PlaylistAddReply, PlaylistsReply,
    PlayRequest, RadioRequest, SimilarArtistsReply, Track,
};
use crate::control::ControlStatus;
use crate::settings::Settings;
use crate::state::{AboutInfo, AppStatus, AppState, ConnectArgs, ConnectReply, PlayerState};

type CmdResult<T> = Result<T, AppError>;

/// Pagination guards: the server accepts any limit, the UI caps at 2000.
fn clamp_page(offset: Option<i64>, limit: Option<i64>) -> (i64, i64) {
    let offset = offset.unwrap_or(0).max(0);
    let limit = limit.unwrap_or(200).clamp(1, 2000);
    (offset, limit)
}

fn clean_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

// ---------------------------------------------------------------------------
// Argument structs (camelCase over the wire)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub fav_only: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumsQuery {
    #[serde(default)]
    pub artist: Option<String>,
    /// "collections" — the artist-page collections shelf (albums the artist
    /// appears on without owning them); anything else lists the artist's own
    /// albums.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub seed: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayListArgs {
    #[serde(default)]
    pub track_ids: Vec<i64>,
    #[serde(default)]
    pub start_index: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadioArgs {
    #[serde(default)]
    pub seed_track_id: Option<i64>,
    #[serde(default)]
    pub seed_artist: Option<String>,
    #[serde(default)]
    pub seed_album: Option<String>,
    #[serde(default)]
    pub station: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueAddArgs {
    #[serde(default)]
    pub track_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub position: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteToggleArgs {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
}

// ---------------------------------------------------------------------------
// Connection & status
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn app_status(state: State<'_, Arc<AppState>>) -> AppStatus {
    state.status()
}

#[tauri::command]
pub async fn app_connect(
    state: State<'_, Arc<AppState>>,
    args: ConnectArgs,
) -> CmdResult<ConnectReply> {
    state.connect(args).await
}

#[tauri::command]
pub async fn app_disconnect(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.disconnect().await
}

#[tauri::command]
pub async fn app_health(state: State<'_, Arc<AppState>>) -> CmdResult<Health> {
    state.current_health().await
}

#[tauri::command]
pub async fn app_probe_server(
    state: State<'_, Arc<AppState>>,
    server_url: String,
) -> CmdResult<Health> {
    state.probe_server(&server_url).await
}

// ---------------------------------------------------------------------------
// Settings & about
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn settings_get(state: State<'_, Arc<AppState>>) -> Settings {
    state.settings_snapshot()
}

#[tauri::command]
pub async fn settings_update(
    state: State<'_, Arc<AppState>>,
    settings: Settings,
) -> CmdResult<Settings> {
    state.update_settings(settings).await
}

/// Live state of the localhost control endpoint (for the Settings screen):
/// the configured port/enabled flag plus whether it is actually listening.
#[tauri::command]
pub fn control_status(state: State<'_, Arc<AppState>>) -> ControlStatus {
    let settings = state.settings_snapshot();
    let runtime = state.control_runtime_snapshot();
    ControlStatus {
        enabled: settings.control_enabled,
        port: settings.control_port,
        running: runtime.running,
        error: runtime.error,
    }
}

#[tauri::command]
pub fn about_get(state: State<'_, Arc<AppState>>) -> AboutInfo {
    state.about()
}

// ---------------------------------------------------------------------------
// Library browsing
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn library_query(
    state: State<'_, Arc<AppState>>,
    query: LibraryQuery,
) -> CmdResult<LibraryPage> {
    let api = state.api_required()?;
    let (offset, limit) = clamp_page(query.offset, query.limit);
    api.library(
        query.q.as_deref().unwrap_or(""),
        query.sort.as_deref().unwrap_or(""),
        query.seed,
        offset,
        limit,
        query.artist.as_deref(),
        query.album.as_deref(),
        query.fav_only.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn artists_query(
    state: State<'_, Arc<AppState>>,
    query: PagedQuery,
) -> CmdResult<ArtistsReply> {
    let api = state.api_required()?;
    let (offset, limit) = clamp_page(query.offset, query.limit);
    api.artists(
        query.q.as_deref().unwrap_or(""),
        query.sort.as_deref().unwrap_or(""),
        query.seed,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
pub async fn albums_query(
    state: State<'_, Arc<AppState>>,
    query: AlbumsQuery,
) -> CmdResult<AlbumsReply> {
    let api = state.api_required()?;
    let (offset, limit) = clamp_page(query.offset, query.limit);
    api.albums(
        query.artist.as_deref(),
        query.kind.as_deref().unwrap_or(""),
        query.q.as_deref().unwrap_or(""),
        query.sort.as_deref().unwrap_or(""),
        query.seed,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
pub async fn track_get(state: State<'_, Arc<AppState>>, id: i64) -> CmdResult<Track> {
    let api = state.api_required()?;
    api.track(id).await
}

#[tauri::command]
pub async fn similar_artists(
    state: State<'_, Arc<AppState>>,
    artist: String,
) -> CmdResult<SimilarArtistsReply> {
    let api = state.api_required()?;
    api.similar_artists(&artist).await
}

#[tauri::command]
pub async fn favorite_recommendations(
    state: State<'_, Arc<AppState>>,
) -> CmdResult<FavoriteRecommendations> {
    let api = state.api_required()?;
    api.favorite_recommendations().await
}

/// Authenticated artwork fetch, returned as a `data:` URL and cached in Rust.
/// The token is applied server-side and never reaches the webview.
#[tauri::command]
pub async fn artwork_url(
    state: State<'_, Arc<AppState>>,
    path: String,
) -> CmdResult<Option<String>> {
    let path = path.trim();
    if path.is_empty() {
        return Ok(None);
    }
    if let Some(cached) = state.cached_artwork(path) {
        return Ok(Some(cached));
    }
    let api = state.api_required()?;
    let (content_type, bytes) = match api.fetch_bytes(path).await {
        Ok(value) => value,
        Err(e) if e.is_not_found() => return Ok(None),
        Err(e) if e.is_auth() => {
            state.mark_auth_required("error.auth");
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    const MAX_ARTWORK: usize = 8 * 1024 * 1024;
    if bytes.is_empty() || bytes.len() > MAX_ARTWORK {
        return Ok(None);
    }
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("image/jpeg")
        .trim()
        .to_string();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let data_url = format!("data:{mime};base64,{encoded}");
    state.cache_artwork(path, data_url.clone());
    Ok(Some(data_url))
}

// ---------------------------------------------------------------------------
// Mixes shelf
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn mixes_list(state: State<'_, Arc<AppState>>) -> CmdResult<MixesReply> {
    let api = state.api_required()?;
    api.mixes().await
}

#[tauri::command]
pub async fn mix_tracks(state: State<'_, Arc<AppState>>, kind: String) -> CmdResult<MixTracks> {
    let api = state.api_required()?;
    api.mix_tracks(&kind).await
}

#[tauri::command]
pub async fn mix_play(
    state: State<'_, Arc<AppState>>,
    kind: String,
    start_track_id: Option<i64>,
    start_index: Option<i64>,
) -> CmdResult<()> {
    state.mix_play(kind, start_track_id, start_index).await
}

#[tauri::command]
pub async fn mix_pack_enqueue(state: State<'_, Arc<AppState>>) -> CmdResult<JobReply> {
    let api = state.api_required()?;
    api.enqueue_mix_pack().await
}

// ---------------------------------------------------------------------------
// Playback: start sessions
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn play_track(state: State<'_, Arc<AppState>>, track_id: i64) -> CmdResult<()> {
    state.play_track(track_id).await
}

#[tauri::command]
pub async fn play_list(
    state: State<'_, Arc<AppState>>,
    args: PlayListArgs,
) -> CmdResult<()> {
    let ids: Vec<i64> = args.track_ids.iter().copied().filter(|id| *id > 0).collect();
    if ids.is_empty() {
        return Err(AppError::invalid("no playable tracks"));
    }
    let start = match args.start_index {
        Some(index) if index >= 0 && (index as usize) < ids.len() => Some(ids[index as usize]),
        _ => ids.first().copied(),
    };
    let req = PlayRequest {
        track_ids: ids,
        start_track_id: start,
        name: clean_text(args.name.as_deref().unwrap_or("")),
        ..Default::default()
    };
    state.play_request(req).await
}

#[tauri::command]
pub async fn play_album(
    state: State<'_, Arc<AppState>>,
    artist: String,
    album: String,
) -> CmdResult<()> {
    let album = clean_text(&album).ok_or_else(|| AppError::invalid("album is required"))?;
    let artist = clean_text(&artist).unwrap_or_default();
    let name = if artist.is_empty() {
        album.clone()
    } else {
        format!("{artist} — {album}")
    };
    state
        .play_request(PlayRequest {
            artist: Some(artist),
            album: Some(album),
            name: Some(name),
            ..Default::default()
        })
        .await
}

#[tauri::command]
pub async fn play_artist(state: State<'_, Arc<AppState>>, artist: String) -> CmdResult<()> {
    let artist = clean_text(&artist).ok_or_else(|| AppError::invalid("artist is required"))?;
    let name = artist.clone();
    state
        .play_request(PlayRequest {
            artist: Some(artist),
            name: Some(name),
            ..Default::default()
        })
        .await
}

#[tauri::command]
pub async fn radio_start(
    state: State<'_, Arc<AppState>>,
    args: RadioArgs,
) -> CmdResult<()> {
    let req = RadioRequest {
        seed_track_id: args.seed_track_id,
        seed_artist: clean_text(args.seed_artist.as_deref().unwrap_or("")),
        seed_album: clean_text(args.seed_album.as_deref().unwrap_or("")),
        session_id: None,
        proximity: None,
        station: args.station,
    };
    state.radio_start(req).await
}

#[tauri::command]
pub async fn radio_tune(
    state: State<'_, Arc<AppState>>,
    proximity: String,
) -> CmdResult<()> {
    state.tune_radio(proximity).await
}

#[tauri::command]
pub async fn session_start(
    state: State<'_, Arc<AppState>>,
    seed_track_id: Option<i64>,
) -> CmdResult<()> {
    state.session_start(seed_track_id).await
}

// ---------------------------------------------------------------------------
// Playback: player bar controls
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn player_state(state: State<'_, Arc<AppState>>) -> PlayerState {
    state.player_snapshot()
}

#[tauri::command]
pub async fn player_play(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.set_playing(true).await
}

#[tauri::command]
pub async fn player_pause(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.set_playing(false).await
}

#[tauri::command]
pub async fn player_toggle(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    let playing = state.player_snapshot().is_playing;
    state.set_playing(!playing).await
}

#[tauri::command]
pub async fn player_next(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.skip().await
}

#[tauri::command]
pub async fn player_previous(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.previous().await
}

#[tauri::command]
pub async fn player_seek(state: State<'_, Arc<AppState>>, position: f64) -> CmdResult<()> {
    state.seek_to(position).await
}

#[tauri::command]
pub async fn player_volume(
    state: State<'_, Arc<AppState>>,
    volume: f64,
) -> CmdResult<f64> {
    Ok(state.set_volume(volume).await)
}

#[tauri::command]
pub async fn player_mute(
    state: State<'_, Arc<AppState>>,
    muted: Option<bool>,
) -> CmdResult<bool> {
    Ok(state.set_muted(muted).await)
}

#[tauri::command]
pub async fn player_like(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.rate("like").await
}

#[tauri::command]
pub async fn player_dislike(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.rate("dislike").await
}

#[tauri::command]
pub fn player_restore(state: State<'_, Arc<AppState>>) {
    state.restore_if_idle(true);
}

#[tauri::command]
pub async fn player_sync_now(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.sync_now().await
}

#[tauri::command]
pub async fn player_dismiss_error(state: State<'_, Arc<AppState>>) -> CmdResult<()> {
    state.dismiss_error().await
}

#[tauri::command]
pub async fn playback_state_get(
    state: State<'_, Arc<AppState>>,
) -> CmdResult<PlaybackStateReply> {
    let api = state.api_required()?;
    api.playback_state_get().await
}

// ---------------------------------------------------------------------------
// Playback: queue & session navigation
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn queue_add(state: State<'_, Arc<AppState>>, args: QueueAddArgs) -> CmdResult<()> {
    let position = clean_text(args.position.as_deref().unwrap_or("")).unwrap_or_else(|| "end".to_string());
    state
        .queue_add(args.track_ids, args.track_id, args.artist, args.album, position)
        .await
}

#[tauri::command]
pub async fn queue_remove(state: State<'_, Arc<AppState>>, index: i64) -> CmdResult<()> {
    state.queue_remove(index).await
}

#[tauri::command]
pub async fn session_jump(
    state: State<'_, Arc<AppState>>,
    index: Option<i64>,
    track_id: Option<i64>,
) -> CmdResult<()> {
    state.jump(index, track_id).await
}

// ---------------------------------------------------------------------------
// Favorites
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn favorites_list(state: State<'_, Arc<AppState>>) -> CmdResult<FavoritesReply> {
    let api = state.api_required()?;
    api.favorites().await
}

#[tauri::command]
pub async fn favorite_toggle(
    state: State<'_, Arc<AppState>>,
    args: FavoriteToggleArgs,
) -> CmdResult<FavoriteReply> {
    let api = state.api_required()?;
    let kind = args.kind.trim();
    if kind != "track" && kind != "artist" && kind != "album" {
        return Err(AppError::invalid("unknown favorite type"));
    }
    let req = FavoriteToggleRequest {
        kind,
        track_id: args.track_id,
        artist: args.artist.as_deref(),
        album: args.album.as_deref(),
    };
    api.favorite_toggle(&req).await
}

// ---------------------------------------------------------------------------
// Later
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn later_list(state: State<'_, Arc<AppState>>) -> CmdResult<LaterReply> {
    let api = state.api_required()?;
    api.later_list().await
}

#[tauri::command]
pub async fn later_add(state: State<'_, Arc<AppState>>, track_id: i64) -> CmdResult<OkReply> {
    let api = state.api_required()?;
    api.later_add(track_id).await
}

#[tauri::command]
pub async fn later_remove(state: State<'_, Arc<AppState>>, track_id: i64) -> CmdResult<OkReply> {
    let api = state.api_required()?;
    api.later_remove(track_id).await
}

// ---------------------------------------------------------------------------
// Listening history
// ---------------------------------------------------------------------------

/// Raw listening events for a time range (GET /api/history). The frontend
/// computes `from`/`to` as UTC instants of the local calendar days it renders.
#[tauri::command]
pub async fn history(
    state: State<'_, Arc<AppState>>,
    from: String,
    to: String,
    limit: Option<i64>,
) -> CmdResult<HistoryReply> {
    let api = state.api_required()?;
    api.history(&from, &to, limit).await
}

// ---------------------------------------------------------------------------
// Playlists
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn playlists_list(state: State<'_, Arc<AppState>>) -> CmdResult<PlaylistsReply> {
    let api = state.api_required()?;
    api.playlists().await
}

#[tauri::command]
pub async fn playlist_get(state: State<'_, Arc<AppState>>, id: i64) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    api.playlist(id).await
}

#[tauri::command]
pub async fn playlist_create(
    state: State<'_, Arc<AppState>>,
    name: String,
    description: Option<String>,
) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    let name = clean_text(&name).ok_or_else(|| AppError::invalid("playlist name is required"))?;
    api.create_playlist(&name, description.as_deref()).await
}

#[tauri::command]
pub async fn playlist_update(
    state: State<'_, Arc<AppState>>,
    id: i64,
    name: String,
    description: Option<String>,
    sort_mode: Option<String>,
    allow_duplicates: Option<bool>,
) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    let name = clean_text(&name).ok_or_else(|| AppError::invalid("playlist name is required"))?;
    api.update_playlist(
        id,
        &name,
        description.as_deref().unwrap_or(""),
        sort_mode.as_deref().unwrap_or("manual"),
        allow_duplicates.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn playlist_delete(state: State<'_, Arc<AppState>>, id: i64) -> CmdResult<OkReply> {
    let api = state.api_required()?;
    api.delete_playlist(id).await
}

#[tauri::command]
pub async fn playlist_add_tracks(
    state: State<'_, Arc<AppState>>,
    id: i64,
    track_ids: Vec<i64>,
) -> CmdResult<PlaylistAddReply> {
    let api = state.api_required()?;
    let ids: Vec<i64> = track_ids.into_iter().filter(|id| *id > 0).collect();
    if ids.is_empty() {
        return Ok(PlaylistAddReply::default());
    }
    api.playlist_add_tracks(id, &ids).await
}

#[tauri::command]
pub async fn playlist_remove_track(
    state: State<'_, Arc<AppState>>,
    id: i64,
    item_id: String,
) -> CmdResult<OkReply> {
    let api = state.api_required()?;
    api.playlist_remove_track(id, &item_id).await
}

#[tauri::command]
pub async fn playlist_reorder(
    state: State<'_, Arc<AppState>>,
    id: i64,
    item_ids: Vec<String>,
) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    api.playlist_reorder(id, item_ids).await
}

#[tauri::command]
pub async fn playlist_duplicate(state: State<'_, Arc<AppState>>, id: i64) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    api.playlist_duplicate(id).await
}

#[tauri::command]
pub async fn playlist_from_queue(
    state: State<'_, Arc<AppState>>,
    id: i64,
) -> CmdResult<Playlist> {
    let session_id = state
        .player_snapshot()
        .session_id
        .ok_or_else(|| AppError::new("no_session", "no active playback session"))?;
    let api = state.api_required()?;
    api.playlist_from_queue(id, &session_id).await
}

#[tauri::command]
pub async fn playlist_from_favorites(
    state: State<'_, Arc<AppState>>,
    name: Option<String>,
) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    api.playlist_from_favorites(name.as_deref()).await
}

#[tauri::command]
pub async fn playlist_from_later(
    state: State<'_, Arc<AppState>>,
    name: Option<String>,
) -> CmdResult<Playlist> {
    let api = state.api_required()?;
    api.playlist_from_later(name.as_deref()).await
}

#[tauri::command]
pub async fn playlist_play(
    state: State<'_, Arc<AppState>>,
    id: i64,
    start_index: Option<i64>,
    start_track_id: Option<i64>,
) -> CmdResult<()> {
    state.playlist_play(id, start_index, start_track_id).await
}

#[tauri::command]
pub async fn playlist_radio(state: State<'_, Arc<AppState>>, id: i64) -> CmdResult<()> {
    state.playlist_radio(id).await
}

// ---------------------------------------------------------------------------
// Window controls (frameless window: the title bar is replaced by in-app
// buttons — see components/topbar.ts). These act on the OS window directly,
// no server involved.
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn window_minimize(window: tauri::WebviewWindow) {
    let _ = window.minimize();
}

/// Toggle maximize/restore; returns the new maximized state so the UI can
/// swap its icon without a follow-up query.
#[tauri::command]
pub fn window_toggle_maximize(window: tauri::WebviewWindow) -> bool {
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
    !maximized
}

/// Requested close — goes through the normal `CloseRequested` flow (hide to
/// tray or quit, per settings), same as the native close button would.
#[tauri::command]
pub fn window_close(window: tauri::WebviewWindow) {
    let _ = window.close();
}

// ---------------------------------------------------------------------------
// Logging & diagnostics
// ---------------------------------------------------------------------------

/// Append a message from the webview (errors, unhandled rejections, failed
/// commands) to the shared log file. Never fails — logging must not break UI.
#[tauri::command]
pub fn log_frontend(level: String, message: String) {
    let level = match level.to_ascii_uppercase().as_str() {
        "ERROR" => "ERROR",
        "WARN" => "WARN",
        "DEBUG" => "DEBUG",
        _ => "INFO",
    };
    let text: String = message.chars().take(4000).collect();
    crate::logging::log(level, "webview", &text);
}

#[derive(Debug, Clone, Serialize)]
pub struct LogsInfo {
    pub path: String,
    pub dir: String,
}

#[tauri::command]
pub fn logs_info() -> CmdResult<LogsInfo> {
    let path = crate::logging::log_path()
        .ok_or_else(|| AppError::internal("logs are not initialized"))?;
    let dir = crate::logging::logs_dir().unwrap_or_else(|| path.clone());
    Ok(LogsInfo {
        path: path.to_string_lossy().into_owned(),
        dir: dir.to_string_lossy().into_owned(),
    })
}

/// Return the tail of the current log file (at most `maxBytes`, capped at
/// 1 MiB) so the Settings screen can show/copy it without leaving the app.
#[tauri::command]
pub fn logs_tail(max_bytes: Option<usize>) -> CmdResult<String> {
    let limit = max_bytes.unwrap_or(128 * 1024).clamp(1024, 1024 * 1024);
    Ok(crate::logging::read_tail(limit))
}

/// Open the logs folder in the system file manager.
#[tauri::command]
pub fn open_logs_dir() -> CmdResult<()> {
    let dir = crate::logging::logs_dir()
        .ok_or_else(|| AppError::internal("logs are not initialized"))?;
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(&dir).spawn();
    result.map(|_| ()).map_err(|e| AppError::internal(format!("open logs dir: {e}")))
}

// ---------------------------------------------------------------------------
// Updates (GitHub nightly releases)
// ---------------------------------------------------------------------------

/// Repo whose rolling releases back the update check. The channel tag is
/// platform-specific: the macOS and Windows workflows each publish their own
/// rolling tag, so build numbers never mix between platforms.
const UPDATE_REPO: &str = "PrepConcedeITIS/pit";

fn update_channel() -> Option<&'static str> {
    match std::env::consts::OS {
        "macos" => Some("nightly"),
        "windows" => Some("windows-nightly"),
        _ => None,
    }
}

/// Extract "Build #<n>" from release notes (both workflows write it).
fn extract_build_number(body: &str) -> Option<u64> {
    let idx = body.find("Build #")? + "Build #".len();
    let digits: String = body[idx..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Days since the Unix epoch (Howard Hinnant's algorithm, the inverse of the
/// civil_from_days helper in logging.rs).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400; // [0, 399]
    let mp = (m + 9) % 12; // Mar = 0
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Parse GitHub's fixed `YYYY-MM-DDTHH:MM:SSZ` timestamp into unix seconds.
fn parse_github_time(value: &str) -> Option<u64> {
    let b = value.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let year: i64 = value[0..4].parse().ok()?;
    let month: i64 = value[5..7].parse().ok()?;
    let day: i64 = value[8..10].parse().ok()?;
    let hour: i64 = value[11..13].parse().ok()?;
    let min: i64 = value[14..16].parse().ok()?;
    let sec: i64 = value[17..19].parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || min > 59
        || sec > 59
    {
        return None;
    }
    let secs = days_from_civil(year, month, day) * 86400 + hour * 3600 + min * 60 + sec;
    if secs < 0 {
        None
    } else {
        Some(secs as u64)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub channel: String,
    pub available: bool,
    pub current_build: u64,
    pub latest_build: Option<u64>,
    pub latest_published_epoch: Option<u64>,
    pub release_url: String,
    pub download_url: Option<String>,
    pub app_version: String,
}

#[tauri::command]
pub async fn check_for_updates() -> CmdResult<UpdateInfo> {
    let channel = update_channel()
        .ok_or_else(|| AppError::internal("no update channel is published for this platform"))?;
    let client = reqwest::Client::builder()
        .user_agent(format!("thepit-desktop/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| AppError::internal(format!("update check: {e}")))?;
    let url = format!("https://api.github.com/repos/{UPDATE_REPO}/releases/tags/{channel}");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("update check: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::internal(format!(
            "GitHub returned {} for the {channel} release",
            resp.status()
        )));
    }
    let value: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| AppError::internal(format!("update check: {e}")))?;

    let current_build: u64 = env!("THEPIT_BUILD_NUMBER").parse().unwrap_or(0);
    let current_epoch: u64 = env!("THEPIT_BUILD_EPOCH").parse().unwrap_or(0);
    let latest_build = value
        .get("body")
        .and_then(|b| b.as_str())
        .and_then(extract_build_number);
    let published_epoch = value
        .get("published_at")
        .and_then(|v| v.as_str())
        .and_then(parse_github_time);
    let available = if current_build > 0 {
        latest_build.is_some_and(|lb| lb > current_build)
    } else {
        // Development build (no run number): fall back to release date vs
        // compile date.
        published_epoch.is_some_and(|pe| pe > current_epoch)
    };
    let fallback_url = format!("https://github.com/{UPDATE_REPO}/releases");
    // (asset name, download URL) pairs; the windows-nightly release carries
    // both the NSIS setup and the MSI, so pick by extension, not by order.
    let assets: Vec<(String, String)> = value
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|asset| {
                    let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let url = asset.get("browser_download_url").and_then(|v| v.as_str());
                    Some((name.to_string(), url?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(UpdateInfo {
        channel: channel.to_string(),
        available,
        current_build,
        latest_build,
        latest_published_epoch: published_epoch,
        release_url: value
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or(&fallback_url)
            .to_string(),
        download_url: pick_download_url(&assets, preferred_asset_ext()),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

/// Asset the in-app installer consumes on this platform: the macOS DMG, the
/// Windows NSIS setup (.exe). Pure function of the extension for tests.
fn preferred_asset_ext() -> &'static str {
    if cfg!(target_os = "macos") {
        ".dmg"
    } else {
        ".exe"
    }
}

/// First asset whose name ends with `preferred_ext` (case-insensitive on both
/// sides), else the first asset; None when the release carries none.
fn pick_download_url(assets: &[(String, String)], preferred_ext: &str) -> Option<String> {
    let ext = preferred_ext.to_ascii_lowercase();
    assets
        .iter()
        .find(|(name, _)| name.to_ascii_lowercase().ends_with(&ext))
        .or_else(|| assets.first())
        .map(|(_, url)| url.clone())
}

/// Open the release page in the system browser. Allowlisted to GitHub URLs
/// (the webview cannot open external URLs on its own).
#[tauri::command]
pub fn open_release_url(url: String) -> CmdResult<()> {
    if !url.starts_with("https://github.com/") {
        return Err(AppError::internal("refusing to open a non-GitHub URL"));
    }
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg(&url)
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(&url).spawn();
    result
        .map(|_| ())
        .map_err(|e| AppError::internal(format!("open url: {e}")))
}

/// Outcome of `install_update`: what the frontend should do next.
#[derive(Debug, Clone, Serialize)]
pub struct UpdateInstallReply {
    /// macOS: the bundle was replaced in place — relaunching runs the new build.
    pub restart_required: bool,
    /// Windows: the NSIS setup is running; the app closes so the installer
    /// can replace the files.
    pub app_closing: bool,
}

/// Download allowlist for in-app install: only release assets of this repo
/// (the `browser_download_url` shape GitHub returns from the releases API;
/// the redirect to the CDN is followed by reqwest).
fn validate_update_url(url: &str) -> Result<(), AppError> {
    let prefix = format!("https://github.com/{UPDATE_REPO}/releases/download/");
    if url.starts_with(&prefix) && url.len() > prefix.len() {
        Ok(())
    } else {
        Err(AppError::internal(
            "refusing to install from a URL outside the release allowlist",
        ))
    }
}

/// Where an in-place update goes: the directory containing the running
/// bundle, unless the app runs from a mounted DMG (`/Volumes/...`) — then
/// /Applications. Pure string logic so the tests run on any host.
#[allow(dead_code)] // macOS-only in release builds; unit-tested everywhere.
fn install_dir_for(exe_path: &str) -> String {
    if exe_path.contains("/Volumes/") {
        return "/Applications".to_string();
    }
    // The swap target lives next to the .app bundle itself.
    let bundle = bundle_path_of(exe_path).unwrap_or_else(|| exe_path.to_string());
    match bundle.rfind('/') {
        Some(idx) if idx > 0 => bundle[..idx].to_string(),
        _ => ".".to_string(),
    }
}

/// Name of the `.app` bundle ancestor of the executable, if any
/// ("/Applications/The Pit.app/Contents/MacOS/thepit-desktop" → "The Pit.app").
#[allow(dead_code)] // macOS-only in release builds; unit-tested everywhere.
fn running_bundle_name(exe_path: &str) -> Option<String> {
    bundle_path_of(exe_path).map(|path| {
        path.rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    })
}

/// Full path of the nearest `.app` ancestor directory of the executable.
#[allow(dead_code)] // macOS-only in release builds; unit-tested everywhere.
fn bundle_path_of(exe_path: &str) -> Option<String> {
    let parts: Vec<&str> = exe_path.split('/').collect();
    if parts.len() < 2 {
        return None;
    }
    // The last part is the binary itself; walk the ancestors from nearest.
    for idx in (1..parts.len() - 1).rev() {
        if parts[idx].ends_with(".app") {
            return Some(parts[..=idx].join("/"));
        }
    }
    None
}

/// Single-quote a string for `/bin/sh -c` (POSIX escaping).
#[allow(dead_code)] // macOS-only in release builds; unit-tested everywhere.
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// GET a release asset into `dest`; returns the byte count.
async fn download_to(
    client: &reqwest::Client,
    url: &str,
    dest: &std::path::Path,
) -> Result<u64, AppError> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("update download: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::internal(format!(
            "update download: HTTP {}",
            resp.status()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::internal(format!("update download: {e}")))?;
    tokio::fs::write(dest, &bytes)
        .await
        .map_err(|e| AppError::internal(format!("update download: write {}: {e}", dest.display())))?;
    crate::logging::info(
        "update",
        &format!("downloaded {} bytes to {}", bytes.len(), dest.display()),
    );
    Ok(bytes.len() as u64)
}

/// Copy `app_src` into a staging bundle, then swap it over the installed one
/// with renames (the running process keeps the old inode until relaunch).
/// Rolls back to the previous bundle when the final rename fails.
///
/// Not cfg-gated although only macOS calls it: `ditto` and the file ops are
/// plain runtime strings/paths, so every host type-checks this code.
#[allow(dead_code)]
async fn swap_bundle(
    dest_dir: &std::path::Path,
    bundle_name: &str,
    app_src: &std::path::Path,
) -> Result<(), AppError> {
    let old = dest_dir.join(bundle_name);
    let staging = dest_dir.join(format!(".{bundle_name}.update-staging"));
    let backup = dest_dir.join(format!(".{bundle_name}.update-backup"));
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let _ = tokio::fs::remove_dir_all(&backup).await;

    let copied = tokio::process::Command::new("ditto")
        .args([app_src, staging.as_path()])
        .status()
        .await
        .map_err(|e| AppError::internal(format!("ditto: {e}")))?;
    if !copied.success() {
        let _ = tokio::fs::remove_dir_all(&staging).await;
        return Err(AppError::internal("ditto failed to copy the new bundle"));
    }

    if old.exists() {
        if let Err(e) = tokio::fs::rename(&old, &backup).await {
            let _ = tokio::fs::remove_dir_all(&staging).await;
            return Err(AppError::internal(format!("move old bundle aside: {e}")));
        }
    }
    if let Err(e) = tokio::fs::rename(&staging, &old).await {
        // Roll back: restore the previous bundle before giving up.
        if backup.exists() {
            let _ = tokio::fs::rename(&backup, &old).await;
        }
        let _ = tokio::fs::remove_dir_all(&staging).await;
        return Err(AppError::internal(format!("replace bundle: {e}")));
    }
    let _ = tokio::fs::remove_dir_all(&backup).await;
    crate::logging::info("update", &format!("bundle replaced in place: {}", old.display()));
    Ok(())
}

/// macOS: mount the DMG, swap the `.app` bundle in place, detach and clean up.
/// Like `swap_bundle`, not cfg-gated — `hdiutil` is a runtime string, so the
/// Windows/macOS-agnostic hosts still type-check the whole path.
#[allow(dead_code)]
async fn install_update_macos(
    download: &std::path::Path,
    work: &std::path::Path,
) -> Result<(), AppError> {
    let exe_path = std::env::current_exe()
        .map_err(|e| AppError::internal(format!("current exe: {e}")))?
        .to_string_lossy()
        .into_owned();
    // An in-place swap only makes sense for an installed bundle; refuse to
    // touch a dev checkout (target/debug/...) instead of writing garbage next
    // to the binary.
    bundle_path_of(&exe_path)
        .ok_or_else(|| AppError::internal("in-app update requires an installed .app bundle"))?;

    let mount = work.join("mnt");
    tokio::fs::create_dir_all(&mount)
        .await
        .map_err(|e| AppError::internal(format!("mount dir: {e}")))?;
    let attached = tokio::process::Command::new("hdiutil")
        .args([
            "attach",
            &*download.to_string_lossy(),
            "-nobrowse",
            "-readonly",
            "-mountpoint",
            &*mount.to_string_lossy(),
        ])
        .output()
        .await
        .map_err(|e| AppError::internal(format!("hdiutil attach: {e}")))?;
    if !attached.status.success() {
        return Err(AppError::internal(format!(
            "hdiutil attach failed: {}",
            String::from_utf8_lossy(&attached.stderr).trim()
        )));
    }

    let result = async {
        // A mounted DMG holds a handful of entries; a blocking listing is fine.
        let app_src = std::fs::read_dir(&mount)
            .map_err(|e| AppError::internal(format!("mounted DMG unreadable: {e}")))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "app"))
            .ok_or_else(|| AppError::internal("no .app bundle inside the DMG"))?;

        let dest_dir_str = install_dir_for(&exe_path);
        let dest_dir = std::path::Path::new(&dest_dir_str);
        tokio::fs::create_dir_all(dest_dir).await.map_err(|e| {
            AppError::internal(format!("install dir {}: {e}", dest_dir.display()))
        })?;
        let bundle_name = running_bundle_name(&exe_path).unwrap_or_else(|| {
            app_src
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "The Pit.app".to_string())
        });
        swap_bundle(dest_dir, &bundle_name, &app_src).await
    }
    .await;

    // Detach and clean up regardless of the outcome (best effort).
    let detached = tokio::process::Command::new("hdiutil")
        .args(["detach", &*mount.to_string_lossy(), "-quiet"])
        .output()
        .await;
    if !matches!(&detached, Ok(out) if out.status.success()) {
        crate::logging::warn("update", "hdiutil detach failed; the mount point may linger");
    }
    let _ = tokio::fs::remove_dir_all(work).await;
    result
}

/// Windows: launch the downloaded NSIS setup detached; the frontend closes
/// the app right after so the installer can replace the files. The installers
/// are unsigned — SmartScreen warns once (see README).
/// Not cfg-gated (see `swap_bundle`): every host type-checks this too.
#[allow(dead_code)]
async fn install_update_windows(download: &std::path::Path) -> Result<(), AppError> {
    tokio::process::Command::new(download)
        .spawn()
        .map_err(|e| AppError::internal(format!("launch installer: {e}")))?;
    crate::logging::info(
        "update",
        &format!("installer launched: {}", download.display()),
    );
    Ok(())
}

/// Install the rolling nightly update in-app. The frontend passes the
/// `download_url` from `check_for_updates`; it is re-validated here against
/// the release allowlist before anything is downloaded or executed.
#[tauri::command]
pub async fn install_update(url: String) -> CmdResult<UpdateInstallReply> {
    validate_update_url(&url)?;
    let client = reqwest::Client::builder()
        .user_agent(format!("thepit-desktop/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| AppError::internal(format!("update: {e}")))?;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let work = std::env::temp_dir().join(format!("thepit-update-{}-{stamp}", std::process::id()));
    tokio::fs::create_dir_all(&work)
        .await
        .map_err(|e| AppError::internal(format!("update: temp dir: {e}")))?;
    crate::logging::info("update", &format!("installing {url} into {}", work.display()));

    let download = work.join("update-download");
    download_to(&client, &url, &download).await?;

    #[cfg(target_os = "macos")]
    return install_update_macos(&download, &work)
        .await
        .map(|_| UpdateInstallReply {
            restart_required: true,
            app_closing: false,
        });
    #[cfg(target_os = "windows")]
    return install_update_windows(&download)
        .await
        .map(|_| UpdateInstallReply {
            restart_required: false,
            app_closing: true,
        });
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = download;
        Err(AppError::internal(
            "no in-app update path for this platform",
        ))
    }
}

/// Close the app (Windows: right after the installer was launched).
#[tauri::command]
pub fn exit_app(handle: tauri::AppHandle) {
    handle.exit(0);
}

/// Relaunch after an in-place macOS update. The single-instance lock is held
/// until this process exits, so the relaunch waits briefly in a detached
/// helper instead of racing the lock (a second launch would only focus the
/// dying window and exit itself).
#[tauri::command]
pub async fn restart_app(handle: tauri::AppHandle) -> CmdResult<()> {
    #[cfg(target_os = "macos")]
    {
        let exe_path = std::env::current_exe()
            .map_err(|e| AppError::internal(format!("current exe: {e}")))?
            .to_string_lossy()
            .into_owned();
        let target = bundle_path_of(&exe_path).unwrap_or(exe_path);
        let script = format!("sleep 1 && open {}", shell_quote(&target));
        tokio::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .spawn()
            .map_err(|e| AppError::internal(format!("relaunch helper: {e}")))?;
        handle.exit(0);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let exe = std::env::current_exe().map_err(|e| AppError::internal(format!("current exe: {e}")))?;
        tokio::process::Command::new(exe)
            .spawn()
            .map_err(|e| AppError::internal(format!("relaunch: {e}")))?;
        handle.exit(0);
        Ok(())
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn extracts_build_number_from_notes() {
        let body = "Rolling arm64 DMG from master (commit 1234567, Build #42). Install without the quarantine step: …";
        assert_eq!(extract_build_number(body), Some(42));
        assert_eq!(extract_build_number("no marker here"), None);
        assert_eq!(extract_build_number("Build #abc"), None);
    }

    #[test]
    fn parses_github_timestamps() {
        // 2024-01-01T00:00:00Z is a known epoch value.
        assert_eq!(parse_github_time("2024-01-01T00:00:00Z"), Some(1704067200));
        assert!(parse_github_time("2026-12-27T17:19:39Z").is_some());
        assert_eq!(parse_github_time("not a time"), None);
        assert_eq!(parse_github_time("2026-13-01T00:00:00Z"), None); // month 13
        assert_eq!(parse_github_time("2026-12-27T24:00:00Z"), None); // hour 24
        assert_eq!(parse_github_time("2026-12-27 17:19:39Z"), None); // no T
    }

    #[test]
    fn update_channel_matches_platform() {
        // The command must never panic; on this machine the channel is either
        // a known tag or None (linux etc.).
        if let Some(channel) = update_channel() {
            assert!(channel == "nightly" || channel == "windows-nightly");
        }
    }

    #[test]
    fn release_asset_urls_pass_the_allowlist() {
        assert!(validate_update_url(&format!(
            "https://github.com/{UPDATE_REPO}/releases/download/nightly/thepit.dmg"
        ))
        .is_ok());
        assert!(validate_update_url(&format!(
            "https://github.com/{UPDATE_REPO}/releases/download/windows-nightly/setup.exe"
        ))
        .is_ok());
    }

    #[test]
    fn foreign_urls_are_refused() {
        assert!(validate_update_url("https://evil.example/pit.dmg").is_err());
        assert!(validate_update_url("https://github.com/other/repo/releases/download/t/x.exe").is_err());
        // http (not https) and a bare prefix are refused too.
        assert!(validate_update_url(&format!(
            "http://github.com/{UPDATE_REPO}/releases/download/nightly/x.dmg"
        ))
        .is_err());
        assert!(validate_update_url(&format!(
            "https://github.com/{UPDATE_REPO}/releases/download/"
        ))
        .is_err());
    }

    #[test]
    fn picks_the_preferred_asset_by_extension() {
        let assets = vec![
            ("The Pit_1.0.0_x64.msi".to_string(), "https://x/msi".to_string()),
            ("The Pit_1.0.0_x64-setup.exe".to_string(), "https://x/exe".to_string()),
        ];
        assert_eq!(pick_download_url(&assets, ".exe").as_deref(), Some("https://x/exe"));
        // Case-insensitive match; no match falls back to the first asset.
        assert_eq!(pick_download_url(&assets, ".EXE").as_deref(), Some("https://x/exe"));
        assert_eq!(pick_download_url(&assets, ".dmg").as_deref(), Some("https://x/msi"));
        assert_eq!(pick_download_url(&[], ".dmg"), None);
    }

    #[test]
    fn install_dir_and_bundle_paths_are_pure() {
        let exe = "/Applications/The Pit.app/Contents/MacOS/thepit-desktop";
        // Installed next to the bundle → update in place.
        assert_eq!(install_dir_for(exe), "/Applications");
        // Running from a mounted DMG → /Applications instead of the read-only mount.
        assert_eq!(
            install_dir_for("/Volumes/The Pit 1.0/The Pit.app/Contents/MacOS/thepit-desktop"),
            "/Applications"
        );
        assert_eq!(running_bundle_name(exe), Some("The Pit.app".to_string()));
        assert_eq!(
            bundle_path_of(exe),
            Some("/Applications/The Pit.app".to_string())
        );
        // A dev binary has no .app ancestor.
        assert_eq!(running_bundle_name("/home/user/target/debug/thepit-desktop"), None);
        assert_eq!(bundle_path_of("/home/user/target/debug/thepit-desktop"), None);
    }

    #[test]
    fn shell_quote_wraps_in_single_quotes() {
        assert_eq!(shell_quote("/Applications/The Pit.app"), "'/Applications/The Pit.app'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_limits_are_clamped() {
        assert_eq!(clamp_page(None, None), (0, 200));
        assert_eq!(clamp_page(Some(-5), Some(0)), (0, 1));
        assert_eq!(clamp_page(Some(50), Some(5000)), (50, 2000));
    }

    #[test]
    fn play_list_args_deserialize_camel_case() {
        let args: PlayListArgs = serde_json::from_str(
            r#"{"trackIds":[3,1,2],"startIndex":1,"name":"My List"}"#,
        )
        .unwrap();
        assert_eq!(args.track_ids, vec![3, 1, 2]);
        assert_eq!(args.start_index, Some(1));
        assert_eq!(args.name.as_deref(), Some("My List"));

        let args: QueueAddArgs = serde_json::from_str(r#"{"trackId":7}"#).unwrap();
        assert_eq!(args.track_id, Some(7));
        assert!(args.position.is_none());
    }
}