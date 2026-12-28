//! Typed HTTP client for the musik Go server.
//!
//! Only this module talks to the network. It is strictly Bearer-only (no
//! cookie jar, no CSRF token) because the Tauri webview never calls the server
//! directly — CORS on the server does not allow the webview origin.

pub mod models;

use std::time::Duration;

use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::logging;

pub use models::*;

/// Error that crosses the Tauri command boundary. Serializes to
/// `{ code, message, status }`; the frontend maps `code` to localized text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub status: Option<u16>,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status: None,
        }
    }

    pub fn status(code: impl Into<String>, message: impl Into<String>, status: u16) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            status: Some(status),
        }
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self::status("auth", message, 401)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("bad_request", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }

    pub fn is_auth(&self) -> bool {
        self.status == Some(401) || self.code == "auth"
    }

    pub fn is_network(&self) -> bool {
        self.code == "network"
    }

    pub fn is_not_found(&self) -> bool {
        self.status == Some(404) || self.code == "not_found" || self.code == "session_not_found"
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl From<reqwest::Error> for AppError {
    fn from(err: reqwest::Error) -> Self {
        // Do not include headers in the message; url is token-free.
        let kind = if err.is_timeout() {
            "timeout"
        } else if err.is_connect() {
            "connect"
        } else {
            "request"
        };
        AppError::new("network", format!("{kind}: {err}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        AppError::new("parse", format!("invalid server response: {err}"))
    }
}

/// Percent-encode one path segment (RFC 3986 unreserved characters stay).
pub fn encode_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Build a query string from optional parameters, skipping empty values.
pub fn build_query(params: &[(&str, Option<String>)]) -> String {
    let mut parts = Vec::new();
    for (key, value) in params {
        if let Some(v) = value {
            if !v.is_empty() {
                parts.push(format!("{}={}", encode_segment(key), encode_segment(v)));
            }
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

#[derive(Clone)]
pub struct ApiClient {
    pub base: String,
    pub token: String,
    pub client_id: String,
    http: reqwest::Client,
}

impl ApiClient {
    pub fn new(
        base: impl Into<String>,
        token: impl Into<String>,
        client_id: impl Into<String>,
        http: reqwest::Client,
    ) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_string(),
            token: token.into(),
            client_id: client_id.into(),
            http,
        }
    }

    pub fn with_token(&self, token: impl Into<String>) -> Self {
        let mut next = self.clone();
        next.token = token.into();
        next
    }

    /// Client used for token exchange / health checks without a saved secret.
    pub fn anonymous(&self) -> Self {
        self.with_token("")
    }

    pub fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else if path.starts_with('/') {
            format!("{}{}", self.base, path)
        } else {
            format!("{}/{}", self.base, path)
        }
    }

    /// Resolve a server-relative media path against the base URL. Only
    /// server-relative paths are accepted so the Bearer token can never be
    /// sent to a foreign host.
    pub fn absolute_path(&self, path: &str) -> Result<String, AppError> {
        if !path.starts_with('/') || path.starts_with("//") {
            return Err(AppError::invalid("media path must be server-relative"));
        }
        Ok(format!("{}{}", self.base, path))
    }

    fn apply_auth(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if self.token.is_empty() {
            rb
        } else {
            let mut value = String::with_capacity(7 + self.token.len());
            value.push_str("Bearer ");
            value.push_str(&self.token);
            match HeaderValue::from_str(&value) {
                Ok(header) => rb.header(AUTHORIZATION, header),
                Err(_) => rb,
            }
        }
    }

    async fn send_raw(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(StatusCode, reqwest::header::HeaderMap, Vec<u8>), AppError> {
        let url = self.url(path);
        let mut rb = self.http.request(method.clone(), &url).timeout(Duration::from_secs(30));
        rb = self.apply_auth(rb);
        if let Some(body) = body {
            rb = rb
                .header(CONTENT_TYPE, "application/json")
                .body(serde_json::to_vec(body).map_err(AppError::from)?);
        }
        let resp = match rb.send().await {
            Ok(resp) => resp,
            Err(err) => {
                let app_err = AppError::from(err);
                logging::warn("api", &format!("{method} {path} failed: {app_err}"));
                return Err(app_err);
            }
        };
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = match resp.bytes().await {
            Ok(bytes) => bytes,
            Err(err) => {
                let app_err = AppError::from(err);
                logging::warn("api", &format!("{method} {path} read failed: {app_err}"));
                return Err(app_err);
            }
        };
        if !status.is_success() {
            let app_err = parse_error(status, &bytes);
            logging::warn(
                "api",
                &format!(
                    "{method} {path} -> {} {}: {}",
                    status.as_u16(),
                    app_err.code,
                    app_err.message.chars().take(300).collect::<String>()
                ),
            );
            return Err(app_err);
        }
        Ok((status, headers, bytes.to_vec()))
    }

    fn parse_body<T: DeserializeOwned>(&self, bytes: &[u8], path: &str) -> Result<T, AppError> {
        serde_json::from_slice(bytes).map_err(|err| {
            let app_err = AppError::from(err);
            logging::warn("api", &format!("parse {path} failed: {app_err}"));
            app_err
        })
    }

    async fn get_value(&self, path: &str) -> Result<Value, AppError> {
        let (_, _, bytes) = self.send_raw(Method::GET, path, None).await?;
        self.parse_body(&bytes, path)
    }

    async fn get_typed<T: DeserializeOwned>(&self, path: &str) -> Result<T, AppError> {
        let (_, _, bytes) = self.send_raw(Method::GET, path, None).await?;
        self.parse_body(&bytes, path)
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &impl Serialize,
    ) -> Result<T, AppError> {
        let value = serde_json::to_value(body).map_err(AppError::from)?;
        self.send_json_value(method, path, Some(&value)).await
    }

    async fn send_json_value<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, AppError> {
        let (_, _, bytes) = self.send_raw(method, path, body).await?;
        self.parse_body(&bytes, path)
    }

    // ---------- auth & health ----------

    pub async fn health(&self) -> Result<Health, AppError> {
        self.get_typed("/api/health").await
    }

    pub async fn auth_me(&self) -> Result<AuthMe, AppError> {
        self.get_typed("/api/auth/me").await
    }

    pub async fn token(&self, req: &TokenRequest<'_>) -> Result<TokenReply, AppError> {
        // Token exchange is unauthenticated.
        let anon = self.anonymous();
        anon.send_json(Method::POST, "/api/auth/token", req).await
    }

    // ---------- library ----------

    #[allow(clippy::too_many_arguments)]
    pub async fn library(
        &self,
        q: &str,
        sort: &str,
        seed: Option<i64>,
        offset: i64,
        limit: i64,
        artist: Option<&str>,
        album: Option<&str>,
        fav_only: bool,
    ) -> Result<LibraryPage, AppError> {
        let query = build_query(&[
            ("q", non_empty(q)),
            ("sort", non_empty(sort)),
            (
                "seed",
                if sort == "random" {
                    seed.map(|s| s.to_string())
                } else {
                    None
                },
            ),
            ("offset", if offset > 0 { Some(offset.to_string()) } else { None }),
            ("limit", if limit > 0 { Some(limit.to_string()) } else { None }),
            ("artist", artist.and_then(non_empty)),
            ("album", album.and_then(non_empty)),
            ("fav", if fav_only { Some("1".to_string()) } else { None }),
        ]);
        let (_, headers, bytes) = self
            .send_raw(Method::GET, &format!("/api/library{query}"), None)
            .await?;
        let tracks: Vec<Track> = serde_json::from_slice(&bytes).map_err(AppError::from)?;
        let total = headers
            .get("X-Total-Count")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(tracks.len() as i64);
        let tracks = tracks.into_iter().map(Track::normalized).collect();
        Ok(LibraryPage { tracks, total })
    }

    pub async fn artists(
        &self,
        q: &str,
        sort: &str,
        seed: Option<i64>,
        offset: i64,
        limit: i64,
    ) -> Result<ArtistsReply, AppError> {
        let query = build_query(&[
            ("q", non_empty(q)),
            ("sort", non_empty(sort)),
            (
                "seed",
                if sort == "random" {
                    seed.map(|s| s.to_string())
                } else {
                    None
                },
            ),
            ("offset", if offset > 0 { Some(offset.to_string()) } else { None }),
            ("limit", if limit > 0 { Some(limit.to_string()) } else { None }),
        ]);
        self.get_typed(&format!("/api/artists{query}")).await
    }

    /// `kind = "collections"` selects the artist-page collections shelf: the
    /// albums the artist appears on without being the album credit. Any
    /// other value (including empty) lists the artist's own albums.
    #[allow(clippy::too_many_arguments)]
    pub async fn albums(
        &self,
        artist: Option<&str>,
        kind: &str,
        q: &str,
        sort: &str,
        seed: Option<i64>,
        offset: i64,
        limit: i64,
    ) -> Result<AlbumsReply, AppError> {
        let query = build_query(&[
            ("artist", artist.and_then(non_empty)),
            ("kind", non_empty(kind)),
            ("q", non_empty(q)),
            ("sort", non_empty(sort)),
            (
                "seed",
                if sort == "random" {
                    seed.map(|s| s.to_string())
                } else {
                    None
                },
            ),
            ("offset", if offset > 0 { Some(offset.to_string()) } else { None }),
            ("limit", if limit > 0 { Some(limit.to_string()) } else { None }),
        ]);
        self.get_typed(&format!("/api/albums{query}")).await
    }

    pub async fn track(&self, id: i64) -> Result<Track, AppError> {
        let t: Track = self.get_typed(&format!("/api/tracks/{id}")).await?;
        Ok(t.normalized())
    }

    pub async fn similar_artists(&self, artist: &str) -> Result<SimilarArtistsReply, AppError> {
        let query = build_query(&[("artist", non_empty(artist))]);
        self.get_typed(&format!("/api/similar/artists{query}")).await
    }

    pub async fn favorite_recommendations(&self) -> Result<FavoriteRecommendations, AppError> {
        self.get_typed("/api/recommend/favorites").await
    }

    // ---------- mixes & radio & playback sessions ----------

    pub async fn mixes(&self) -> Result<MixesReply, AppError> {
        self.get_typed("/api/mixes").await
    }

    pub async fn mix_tracks(&self, kind: &str) -> Result<MixTracks, AppError> {
        self.get_typed(&format!("/api/mixes/{}/tracks", encode_segment(kind)))
            .await
    }

    pub async fn mix_play(&self, kind: &str, req: &MixPlayRequest) -> Result<SessionReply, AppError> {
        self.send_json(
            Method::POST,
            &format!("/api/mixes/{}/play", encode_segment(kind)),
            req,
        )
        .await
    }

    pub async fn play(&self, req: &PlayRequest) -> Result<SessionReply, AppError> {
        self.send_json(Method::POST, "/api/play", req).await
    }

    pub async fn session_start(&self, seed_track_id: Option<i64>) -> Result<SessionReply, AppError> {
        let req = SeedRequest { seed_track_id };
        self.send_json(Method::POST, "/api/session/start", &req).await
    }

    pub async fn radio_start(&self, req: &RadioRequest) -> Result<SessionReply, AppError> {
        self.send_json(Method::POST, "/api/radio/start", req).await
    }

    pub async fn now(&self, session_id: &str) -> Result<SessionReply, AppError> {
        let query = build_query(&[("session_id", non_empty(session_id))]);
        self.get_typed(&format!("/api/now{query}")).await
    }

    pub async fn event(&self, req: &EventRequest) -> Result<EventReply, AppError> {
        self.send_json(Method::POST, "/api/events", req).await
    }

    pub async fn playback_state_get(&self) -> Result<PlaybackStateReply, AppError> {
        self.get_typed("/api/playback/state").await
    }

    pub async fn playback_state_put(
        &self,
        req: &PlaybackStatePut,
    ) -> Result<PlaybackStateReply, AppError> {
        self.send_json(Method::PUT, "/api/playback/state", req).await
    }

    pub async fn session_jump(
        &self,
        session_id: &str,
        index: Option<i64>,
        track_id: Option<i64>,
    ) -> Result<SessionReply, AppError> {
        let req = JumpRequest {
            session_id,
            index,
            track_id,
        };
        self.send_json(Method::POST, "/api/session/jump", &req).await
    }

    pub async fn session_back(&self, session_id: &str) -> Result<SessionReply, AppError> {
        self.send_json(Method::POST, "/api/session/back", &BackRequest { session_id })
            .await
    }

    pub async fn queue_add(&self, req: &QueueAddRequest) -> Result<SessionReply, AppError> {
        self.send_json(Method::POST, "/api/session/queue", req).await
    }

    pub async fn queue_remove(&self, session_id: &str, index: i64) -> Result<SessionReply, AppError> {
        let req = QueueRemoveRequest { session_id, index };
        self.send_json(Method::DELETE, "/api/session/queue", &req).await
    }

    // ---------- favorites & later ----------

    pub async fn favorites(&self) -> Result<FavoritesReply, AppError> {
        let value = self.get_value("/api/favorites").await?;
        match value {
            // Very old installations returned a flat array of tracks.
            Value::Array(_) => {
                let tracks: Vec<Track> = serde_json::from_value(value)?;
                let entries: Vec<FavoriteEntry> = tracks
                    .into_iter()
                    .map(|t| FavoriteEntry {
                        track_id: t.key(),
                        track: Some(t),
                        ..Default::default()
                    })
                    .collect();
                Ok(FavoritesReply {
                    ids: entries.iter().map(|e| e.track_id).collect(),
                    count: Some(entries.len() as i64),
                    tracks: entries,
                    ..Default::default()
                })
            }
            other => Ok(serde_json::from_value(other)?),
        }
    }

    pub async fn favorite_toggle(
        &self,
        req: &FavoriteToggleRequest<'_>,
    ) -> Result<FavoriteReply, AppError> {
        self.send_json(Method::POST, "/api/favorites/toggle", req)
            .await
    }

    pub async fn later_list(&self) -> Result<LaterReply, AppError> {
        self.get_typed("/api/later").await
    }

    pub async fn later_add(&self, track_id: i64) -> Result<OkReply, AppError> {
        #[derive(Serialize)]
        struct Body {
            track_id: i64,
        }
        self.send_json(Method::POST, "/api/later", &Body { track_id })
            .await
    }

    pub async fn later_remove(&self, track_id: i64) -> Result<OkReply, AppError> {
        self.send_json_value(Method::DELETE, "/api/later", Some(&serde_json::json!({ "track_id": track_id })))
            .await
    }

    // ---------- listening history ----------

    /// Raw listening events for a time range. `from`/`to` are RFC3339 UTC
    /// instants computed by the frontend for the local calendar days it
    /// renders; the server only filters and normalizes (docs/API.md).
    pub async fn history(&self, from: &str, to: &str, limit: Option<i64>) -> Result<HistoryReply, AppError> {
        let query = build_query(&[
            ("from", non_empty(from)),
            ("to", non_empty(to)),
            ("limit", limit.filter(|n| *n > 0).map(|n| n.to_string())),
        ]);
        self.get_typed(&format!("/api/history{query}")).await
    }

    // ---------- playlists ----------

    pub async fn playlists(&self) -> Result<PlaylistsReply, AppError> {
        self.get_typed("/api/playlists").await
    }

    pub async fn playlist(&self, id: i64) -> Result<Playlist, AppError> {
        self.get_typed(&format!("/api/playlists/{id}")).await
    }

    pub async fn create_playlist(
        &self,
        name: &str,
        description: Option<&str>,
    ) -> Result<Playlist, AppError> {
        let req = PlaylistCreateRequest {
            name,
            description: description.map(str::trim).filter(|s| !s.is_empty()),
            kind: "manual",
            sort_mode: None,
            allow_duplicates: None,
        };
        self.send_json(Method::POST, "/api/playlists", &req).await
    }

    pub async fn update_playlist(
        &self,
        id: i64,
        name: &str,
        description: &str,
        sort_mode: &str,
        allow_duplicates: bool,
    ) -> Result<Playlist, AppError> {
        let req = PlaylistUpdateRequest {
            name,
            description,
            sort_mode: if sort_mode.is_empty() { "manual" } else { sort_mode },
            allow_duplicates,
        };
        self.send_json(Method::PATCH, &format!("/api/playlists/{id}"), &req)
            .await
    }

    pub async fn delete_playlist(&self, id: i64) -> Result<OkReply, AppError> {
        self.send_json_value(Method::DELETE, &format!("/api/playlists/{id}?hard=1"), None)
            .await
    }

    pub async fn playlist_add_tracks(
        &self,
        id: i64,
        track_ids: &[i64],
    ) -> Result<PlaylistAddReply, AppError> {
        let req = PlaylistAddTracksRequest {
            track_ids: track_ids.to_vec(),
            track_id: None,
            source: Some("manual".to_string()),
        };
        self.send_json(Method::POST, &format!("/api/playlists/{id}/tracks"), &req)
            .await
    }

    pub async fn playlist_remove_track(&self, id: i64, item_id: &str) -> Result<OkReply, AppError> {
        let path = format!(
            "/api/playlists/{id}/tracks/{}",
            encode_segment(item_id)
        );
        self.send_json_value(Method::DELETE, &path, None).await
    }

    pub async fn playlist_reorder(
        &self,
        id: i64,
        item_ids: Vec<String>,
    ) -> Result<Playlist, AppError> {
        let req = PlaylistReorderRequest { item_ids };
        self.send_json(Method::POST, &format!("/api/playlists/{id}/reorder"), &req)
            .await
    }

    pub async fn playlist_duplicate(&self, id: i64) -> Result<Playlist, AppError> {
        self.send_json_value(
            Method::POST,
            &format!("/api/playlists/{id}/duplicate"),
            Some(&serde_json::json!({})),
        )
        .await
    }

    pub async fn playlist_from_queue(
        &self,
        id: i64,
        session_id: &str,
    ) -> Result<Playlist, AppError> {
        let req = SessionIdRequest { session_id };
        self.send_json(Method::POST, &format!("/api/playlists/{id}/from-queue"), &req)
            .await
    }

    pub async fn playlist_from_favorites(&self, name: Option<&str>) -> Result<Playlist, AppError> {
        let req = PlaylistNameRequest { name };
        self.send_json(Method::POST, "/api/playlists/from-favorites", &req)
            .await
    }

    pub async fn playlist_from_later(&self, name: Option<&str>) -> Result<Playlist, AppError> {
        let req = PlaylistNameRequest { name };
        self.send_json(Method::POST, "/api/playlists/from-later", &req)
            .await
    }

    pub async fn playlist_play(
        &self,
        id: i64,
        start_index: Option<i64>,
        start_track_id: Option<i64>,
    ) -> Result<SessionReply, AppError> {
        let req = PlaylistPlayRequest {
            start_index,
            start_track_id,
        };
        self.send_json(Method::POST, &format!("/api/playlists/{id}/play"), &req)
            .await
    }

    pub async fn playlist_radio(&self, id: i64) -> Result<SessionReply, AppError> {
        self.send_json_value(
            Method::POST,
            &format!("/api/playlists/{id}/radio"),
            Some(&serde_json::json!({})),
        )
        .await
    }

    // ---------- misc ----------

    pub async fn enqueue_mix_pack(&self) -> Result<JobReply, AppError> {
        self.send_json_value(
            Method::POST,
            "/api/jobs/mix_pack",
            Some(&serde_json::json!({})),
        )
        .await
    }

    /// Fetch an authenticated server-relative resource (artwork / artist photo).
    pub async fn fetch_bytes(&self, path: &str) -> Result<(String, Vec<u8>), AppError> {
        if !path.starts_with('/') || path.starts_with("//") {
            return Err(AppError::invalid("media path must be server-relative"));
        }
        let url = format!("{}{}", self.base, path);
        let rb = self
            .apply_auth(self.http.get(&url).timeout(Duration::from_secs(20)));
        let resp = rb.send().await?;
        let status = resp.status();
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image/jpeg")
            .to_string();
        let bytes = resp.bytes().await.map_err(AppError::from)?;
        if !status.is_success() {
            return Err(parse_error(status, &bytes));
        }
        Ok((content_type, bytes.to_vec()))
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Parse a server error body `{"error": "...", "code": "..."}` (or plain text)
/// into a structured `AppError`.
pub fn parse_error(status: StatusCode, body: &[u8]) -> AppError {
    let code_num = status.as_u16();
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim();
    #[derive(Deserialize)]
    struct ServerError {
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        code: Option<String>,
    }
    let parsed: Option<ServerError> = serde_json::from_str(trimmed).ok();
    let server_code = parsed
        .as_ref()
        .and_then(|e| e.code.clone())
        .filter(|c| !c.trim().is_empty());
    let server_msg = parsed
        .as_ref()
        .and_then(|e| e.error.clone())
        .filter(|m| !m.trim().is_empty());
    let message = server_msg.unwrap_or_else(|| {
        if trimmed.is_empty() {
            status
                .canonical_reason()
                .unwrap_or("server error")
                .to_string()
        } else {
            trimmed.chars().take(200).collect()
        }
    });
    if code_num == 401 {
        return AppError::status("auth", message, 401);
    }
    if code_num == 429 {
        return AppError::status("rate_limited", message, 429);
    }
    let code = server_code.unwrap_or_else(|| match code_num {
        400 | 422 => "bad_request".to_string(),
        403 => "forbidden".to_string(),
        404 => "not_found".to_string(),
        409 => "conflict".to_string(),
        _ => "server".to_string(),
    });
    AppError::status(code, message, code_num)
}

/// Validate and normalize a server URL: http(s) only, no credentials, query,
/// fragment or trailing slash.
pub fn validate_server_url(input: &str) -> Result<String, AppError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid("server URL is required"));
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| AppError::status("bad_url", "invalid server URL", 400))?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return Err(AppError::status("bad_url", "server URL must use http or https", 400)),
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::status(
            "bad_url",
            "server URL must not contain credentials",
            400,
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(AppError::status(
            "bad_url",
            "server URL must not contain a query or fragment",
            400,
        ));
    }
    if parsed.host_str().is_none() {
        return Err(AppError::status("bad_url", "server URL has no host", 400));
    }
    let mut normalized = parsed;
    let trimmed_path = normalized.path().trim_end_matches('/').to_string();
    normalized.set_path(&trimmed_path);
    Ok(normalized.to_string().trim_end_matches('/').to_string())
}

/// Build the default reqwest client: no cookie store (Bearer only), rustls TLS,
/// sane timeouts.
pub fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("ThePit/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}
