//! Hand-written serde structs mirroring the Go server's JSON shapes
//! (docs/API.md, docs/openapi.yaml, player/internal/api/*.go).
//! Every collection/optional field carries `#[serde(default)]` because the
//! server omits empty fields in different responses.

use serde::{Deserialize, Serialize};

fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

/// Treat an explicit JSON `null` as the type's default, just like a missing
/// field: Go nil slices serialize as `null` and some server versions send
/// `"queue": null` or similar where the contract promises an array. Without
/// this, `#[serde(default)]` only covers absent keys and serde fails with
/// `invalid type: null, expected a sequence`.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TrackPassport {
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub bitrate: Option<i64>,
    #[serde(default)]
    pub sample_rate: Option<i64>,
    #[serde(default)]
    pub channels: Option<i64>,
    #[serde(default)]
    pub lufs: Option<f64>,
    #[serde(default)]
    pub bpm: Option<f64>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub year: Option<i64>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub genres: Vec<String>,
    #[serde(default)]
    pub plays: Option<i64>,
    #[serde(default)]
    pub finishes: Option<i64>,
    #[serde(default)]
    pub early_skips: Option<i64>,
    #[serde(default)]
    pub last_played_at: Option<String>,
}

/// A track as returned by `/api/library`, `/api/now`, `/api/events`, queue
/// replies and `/api/tracks/{id}`. `id` is used by now-playing responses,
/// `track_id` by queue items and playlist rows.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Track {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artists: Vec<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub album_artist: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub artwork: Option<String>,
    #[serde(default)]
    pub stream: Option<String>,
    #[serde(default)]
    pub impression_id: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub cluster_id: Option<i64>,
    #[serde(default)]
    pub ready: Option<bool>,
    #[serde(default)]
    pub position: Option<usize>,
    #[serde(default)]
    pub current: Option<bool>,
    #[serde(default)]
    pub plays: Option<i64>,
    #[serde(default)]
    pub early_skips: Option<i64>,
    #[serde(default)]
    pub last_played_at: Option<String>,
    #[serde(default)]
    pub passport: Option<TrackPassport>,
    #[serde(default)]
    pub explanation: Option<String>,
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default)]
    pub cosine: Option<f64>,
}

impl Track {
    pub fn key(&self) -> i64 {
        if self.id > 0 {
            self.id
        } else {
            self.track_id.unwrap_or(0)
        }
    }

    pub fn is_ready(&self) -> bool {
        self.ready.unwrap_or(true) && self.key() > 0
    }

    pub fn stream_path(&self) -> String {
        if let Some(p) = non_empty(&self.stream) {
            return p.to_string();
        }
        format!("/api/stream/{}", self.key())
    }

    pub fn artist_display(&self) -> String {
        if let Some(a) = non_empty(&self.artist) {
            return a.to_string();
        }
        if !self.artists.is_empty() {
            return self.artists.join(", ");
        }
        String::new()
    }

    /// Fill in `id` from `track_id` (and vice versa) so both forms are usable.
    pub fn normalized(mut self) -> Self {
        if self.id <= 0 {
            if let Some(tid) = self.track_id {
                self.id = tid;
            }
        }
        if self.track_id.is_none() && self.id > 0 {
            self.track_id = Some(self.id);
        }
        self
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RadioAnchor {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub proximity: String,
}

/// Response of `/api/play`, `/api/radio/start`, `/api/session/start`,
/// `/api/session/jump`, `/api/session/back`, `/api/session/queue`,
/// `/api/playlists/{id}/play|radio`, `/api/mixes/{kind}/play`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SessionReply {
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub index: Option<i64>,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub current: Option<Track>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub queue: Vec<Track>,
    #[serde(default)]
    pub tracks: Option<Vec<Track>>,
    #[serde(default)]
    pub fixed: Option<bool>,
    #[serde(default)]
    pub maturity: Option<String>,
    #[serde(default)]
    pub anchor: Option<RadioAnchor>,
    #[serde(default)]
    pub next_source: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub context_ids: Vec<String>,
    #[serde(default)]
    pub added: Option<i64>,
    #[serde(default)]
    pub position: Option<String>,
    #[serde(default)]
    pub next: Option<Track>,
    #[serde(default)]
    pub ended: Option<bool>,
    #[serde(default)]
    pub ignored: Option<bool>,
    #[serde(default)]
    pub rating: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Response of `POST /api/events`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EventReply {
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub index: Option<i64>,
    #[serde(default)]
    pub next: Option<Track>,
    #[serde(default)]
    pub next_id: Option<i64>,
    #[serde(default)]
    pub current: Option<i64>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub queue: Vec<Track>,
    #[serde(default)]
    pub tracks: Option<Vec<Track>>,
    #[serde(default)]
    pub ended: bool,
    #[serde(default)]
    pub ignored: bool,
    #[serde(default)]
    pub fixed: Option<bool>,
    #[serde(default)]
    pub rating: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub maturity: Option<String>,
    #[serde(default)]
    pub signed_weight: Option<f64>,
    #[serde(default)]
    pub flipped: Option<bool>,
    #[serde(default)]
    pub anchor: Option<RadioAnchor>,
    #[serde(default)]
    pub next_source: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EventRequest {
    #[serde(rename = "type")]
    pub kind: String,
    pub event_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub impression_id: Option<String>,
    pub client_id: String,
    pub device_id: String,
    pub track_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub listened_sec: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Health {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub api_version: Option<String>,
    #[serde(default)]
    pub auth: Option<bool>,
    #[serde(default)]
    pub tracks: Option<i64>,
    #[serde(default)]
    pub dim: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AuthMe {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub auth_enabled: Option<bool>,
    #[serde(default)]
    pub multi_user: Option<bool>,
    #[serde(default)]
    pub authenticated: Option<bool>,
    #[serde(default)]
    pub oidc: Option<bool>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub profiles: Vec<AccountProfile>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AccountProfile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DeviceToken {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub profile_name: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TokenReply {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub device: Option<DeviceToken>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub profiles: Vec<AccountProfile>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ArtistRow {
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub tracks: Option<i64>,
    #[serde(default)]
    pub cover_track_id: Option<i64>,
    #[serde(default)]
    pub artwork: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub favorited: Option<bool>,
    #[serde(default)]
    pub cosine: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AlbumRow {
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub tracks: Option<i64>,
    #[serde(default)]
    pub cover_track_id: Option<i64>,
    #[serde(default)]
    pub artwork: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub favorited: Option<bool>,
    #[serde(default)]
    pub cosine: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ArtistsReply {
    #[serde(default, deserialize_with = "null_as_default")]
    pub artists: Vec<ArtistRow>,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub total: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AlbumsReply {
    #[serde(default, deserialize_with = "null_as_default")]
    pub albums: Vec<AlbumRow>,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub total: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SimilarArtistsReply {
    #[serde(default)]
    pub seed: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artists: Vec<ArtistRow>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LibraryPage {
    #[serde(default, deserialize_with = "null_as_default")]
    pub tracks: Vec<Track>,
    pub total: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Mix {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub tracks: i64,
    #[serde(default)]
    pub cover_track_id: Option<i64>,
    #[serde(default)]
    pub highlight: bool,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub today: bool,
    #[serde(default)]
    pub ready: Option<bool>,
    #[serde(default)]
    pub generated_at: Option<String>,
    #[serde(default)]
    pub age_seconds: Option<i64>,
    #[serde(default)]
    pub special: Option<String>,
    #[serde(default)]
    pub playlist_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MixesReply {
    #[serde(default, deserialize_with = "null_as_default")]
    pub mixes: Vec<Mix>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub today_weekday: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MixTracks {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FavoriteEntry {
    #[serde(default)]
    pub r#type: Option<String>,
    #[serde(default)]
    pub track_id: i64,
    #[serde(default)]
    pub track: Option<Track>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub position: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FavoriteCounts {
    #[serde(default)]
    pub tracks: i64,
    #[serde(default)]
    pub artists: i64,
    #[serde(default)]
    pub albums: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FavoritesReply {
    #[serde(default, deserialize_with = "null_as_default")]
    pub tracks: Vec<FavoriteEntry>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artists: Vec<ArtistRow>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub albums: Vec<AlbumRow>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub ids: Vec<i64>,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub counts: Option<FavoriteCounts>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FavoriteReply {
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub favorited: bool,
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub track_id: Option<i64>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub count: Option<i64>,
    #[serde(default)]
    pub counts: Option<FavoriteCounts>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct FavoriteRecommendations {
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tracks: Vec<Track>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub artists: Vec<ArtistRow>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub albums: Vec<AlbumRow>,
    #[serde(default)]
    pub empty: bool,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub explanation: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LaterEntry {
    #[serde(default)]
    pub track_id: i64,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub stream: Option<Track>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LaterReply {
    #[serde(default, deserialize_with = "null_as_default")]
    pub tracks: Vec<LaterEntry>,
    #[serde(default)]
    pub count: Option<i64>,
}

/// One listening event from GET /api/history (Go `db.HistoryEvent`); `ts` is
/// an RFC3339 UTC instant, the client converts it to the device timezone.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HistoryEvent {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub track_id: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub position_sec: Option<f64>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    #[serde(default)]
    pub listened_sec: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HistoryReply {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default, deserialize_with = "null_as_default")]
    pub events: Vec<HistoryEvent>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlaylistItem {
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub track_id: i64,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub unresolved: bool,
    #[serde(default)]
    pub unresolved_artist: Option<String>,
    #[serde(default)]
    pub unresolved_title: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(rename = "type", default)]
    pub ptype: Option<String>,
    #[serde(default)]
    pub track_count: Option<i64>,
    #[serde(default)]
    pub cover_track_id: Option<i64>,
    #[serde(default)]
    pub cover_artwork: Option<String>,
    #[serde(default)]
    pub sort_mode: Option<String>,
    #[serde(default)]
    pub rule_json: Option<String>,
    #[serde(default)]
    pub allow_duplicates: Option<bool>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub tracks: Vec<PlaylistItem>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlaylistsReply {
    #[serde(default, deserialize_with = "null_as_default")]
    pub playlists: Vec<Playlist>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlaylistAddReply {
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub added: i64,
    #[serde(default)]
    pub skipped: i64,
    #[serde(default)]
    pub item_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlaybackStateDto {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub track_id: i64,
    #[serde(default)]
    pub position_sec: f64,
    #[serde(default)]
    pub listened_sec: f64,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PlaybackStateReply {
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub state: Option<PlaybackStateDto>,
    #[serde(default)]
    pub track: Option<Track>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaybackStatePut {
    pub session_id: String,
    pub track_id: i64,
    pub position_sec: f64,
    pub listened_sec: f64,
    pub playing: bool,
    pub client_id: String,
    pub claim: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct JobReply {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub job_id: Option<i64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OkReply {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub count: Option<i64>,
}

// ---- request payloads (serialized into JSON) ----

#[derive(Debug, Clone, Serialize)]
pub struct TokenRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<&'a str>,
    pub password: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<&'a str>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PlayRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub track_ids: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_track_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RadioRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_track_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proximity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub station: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct QueueAddRequest {
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub track_ids: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<i64>,
    pub position: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueueRemoveRequest<'a> {
    pub session_id: &'a str,
    pub index: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct JumpRequest<'a> {
    pub session_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackRequest<'a> {
    pub session_id: &'a str,
}

#[derive(Debug, Clone, Serialize)]
pub struct FavoriteToggleRequest<'a> {
    #[serde(rename = "type")]
    pub kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistCreateRequest<'a> {
    pub name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<&'a str>,
    #[serde(rename = "type")]
    pub kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_mode: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_duplicates: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistUpdateRequest<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub sort_mode: &'a str,
    pub allow_duplicates: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistAddTracksRequest {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub track_ids: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistReorderRequest {
    pub item_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlaylistNameRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionIdRequest<'a> {
    pub session_id: &'a str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct PlaylistPlayRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_index: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_track_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct MixPlayRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_track_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_index: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SeedRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed_track_id: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_reply_accepts_null_queue() {
        // Older servers send `"queue": null` for a fixed session whose current
        // track is the last one (single-track /api/play, end of album). Clients
        // must treat it as an empty queue instead of failing the whole reply.
        let reply: SessionReply = serde_json::from_str(
            r#"{"count":1,"current":{"album":"Album","artist":"Artist","duration":180.0,"id":11,"ready":true,"stream":"/api/stream/11","title":"Song"},"fixed":true,"index":0,"kind":"listen","mode":"listen","name":"Song","queue":null,"session_id":"s1","tracks":null}"#,
        )
        .expect("null queue should deserialize");
        assert!(reply.queue.is_empty());
        assert!(reply.tracks.is_none());
        assert_eq!(reply.current.unwrap().id, 11);

        let event: EventReply = serde_json::from_str(
            r#"{"ok":true,"session_id":"s1","ended":true,"next_id":0,"queue":null}"#,
        )
        .expect("null event queue should deserialize");
        assert!(event.queue.is_empty());
        assert!(event.ended);
    }

    #[test]
    fn collections_accept_null_as_empty() {
        let passport: TrackPassport =
            serde_json::from_str(r#"{"format":"FLAC","genres":null}"#).unwrap();
        assert!(passport.genres.is_empty());

        let track: Track = serde_json::from_str(
            r#"{"id":11,"artist":"Artist","title":"Song","artists":null}"#,
        )
        .unwrap();
        assert!(track.artists.is_empty());

        let favs: FavoritesReply = serde_json::from_str(
            r#"{"tracks":null,"artists":null,"albums":null,"ids":null,"count":0}"#,
        )
        .unwrap();
        assert!(favs.tracks.is_empty() && favs.artists.is_empty());
        assert!(favs.albums.is_empty() && favs.ids.is_empty());

        let mixes: MixesReply = serde_json::from_str(r#"{"mixes":null}"#).unwrap();
        assert!(mixes.mixes.is_empty());

        let later: LaterReply = serde_json::from_str(r#"{"tracks":null,"count":0}"#).unwrap();
        assert!(later.tracks.is_empty());

        let history: HistoryReply = serde_json::from_str(r#"{"from":null,"to":null,"events":null}"#).unwrap();
        assert!(history.events.is_empty() && !history.truncated);
        let history_full: HistoryReply = serde_json::from_str(
            r#"{"from":"2026-12-21T00:00:00Z","to":"2026-12-28T00:00:00Z","truncated":false,"events":[{"id":1,"ts":"2026-12-27T20:00:00Z","track_id":7,"title":"T","artist":"A","album":"B","action":"track_start","listened_sec":120.5}]}"#,
        )
        .unwrap();
        assert_eq!(history_full.events.len(), 1);
        assert_eq!(history_full.events[0].track_id, 7);
        assert_eq!(history_full.events[0].listened_sec, Some(120.5));

        let playlist: Playlist =
            serde_json::from_str(r#"{"id":1,"name":"Mix","tracks":null}"#).unwrap();
        assert!(playlist.tracks.is_empty());

        let playlists: PlaylistsReply =
            serde_json::from_str(r#"{"playlists":null}"#).unwrap();
        assert!(playlists.playlists.is_empty());

        let recs: FavoriteRecommendations = serde_json::from_str(
            r#"{"ok":false,"empty":true,"tracks":null,"artists":null,"albums":null}"#,
        )
        .unwrap();
        assert!(recs.tracks.is_empty() && recs.artists.is_empty() && recs.albums.is_empty());

        let similar: SimilarArtistsReply =
            serde_json::from_str(r#"{"seed":"A","artists":null}"#).unwrap();
        assert!(similar.artists.is_empty());

        // A real array still parses into the same fields.
        let reply: SessionReply = serde_json::from_str(
            r#"{"queue":[{"track_id":22,"id":22,"artist":"Artist","title":"Next"}]}"#,
        )
        .unwrap();
        assert_eq!(reply.queue.len(), 1);
        assert_eq!(reply.queue[0].key(), 22);
    }
}
