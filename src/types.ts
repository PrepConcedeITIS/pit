// TypeScript mirrors of the musik Go server DTOs (snake_case, as served by the API)
// plus the camelCase DTOs returned by the Rust Tauri commands.

export interface TrackPassport {
  format?: string | null;
  bitrate?: number | null;
  sample_rate?: number | null;
  channels?: number | null;
  lufs?: number | null;
  bpm?: number | null;
  key?: string | null;
  mode?: string | null;
  year?: number | null;
  duration?: number | null;
  genres?: string[];
  plays?: number | null;
  finishes?: number | null;
  early_skips?: number | null;
  last_played_at?: string | null;
}

export interface Track {
  id?: number;
  track_id?: number;
  artist?: string | null;
  artists?: string[];
  title?: string | null;
  album?: string | null;
  album_artist?: string | null;
  duration?: number | null;
  artwork?: string | null;
  stream?: string | null;
  impression_id?: string | null;
  request_id?: string | null;
  source?: string | null;
  cluster_id?: number | null;
  ready?: boolean;
  position?: number | null;
  current?: boolean;
  plays?: number;
  early_skips?: number;
  last_played_at?: string | null;
  passport?: TrackPassport | null;
  explanation?: string | null;
  score?: number | null;
  cosine?: number | null;
}

export interface RadioAnchor {
  kind: string;
  track_id?: number;
  artist?: string;
  album?: string;
  label?: string;
  proximity?: string;
}

export interface RadioStart {
  ok?: boolean;
  session_id?: string | null;
  current?: Track | null;
  queue?: Track[];
  tracks?: Track[];
  fixed?: boolean;
  anchor?: RadioAnchor | null;
  name?: string | null;
  mode?: string | null;
  maturity?: string | null;
  index?: number;
  count?: number;
  next_source?: string | null;
  context_ids?: string[];
  added?: number;
  position?: string;
}

export interface EventReply {
  ok?: boolean;
  session_id?: string | null;
  next?: Track | null;
  queue?: Track[];
  tracks?: Track[];
  ended?: boolean;
  ignored?: boolean;
  rating?: string | null;
  reason?: string | null;
  fixed?: boolean;
  mode?: string | null;
  maturity?: string | null;
  index?: number;
  name?: string | null;
}

export interface Health {
  ok?: boolean;
  version?: string | null;
  api_version?: string | null;
  auth?: boolean | null;
  tracks?: number;
  dim?: number;
}

export interface AuthMe {
  ok?: boolean;
  auth_enabled?: boolean;
  multi_user?: boolean;
  authenticated?: boolean;
  oidc?: boolean;
}

export interface AccountProfile {
  id: string;
  name: string;
  is_default?: boolean;
}

export interface DeviceToken {
  id: string;
  profile_id: string;
  profile_name?: string;
  expires_at?: string;
}

export interface TokenReply {
  token: string;
  device?: DeviceToken | null;
  profiles?: AccountProfile[];
}

export interface ArtistRow {
  artist: string;
  tracks?: number;
  cover_track_id?: number | null;
  artwork?: string | null;
  type?: string;
  favorited?: boolean;
  cosine?: number | null;
}

export interface AlbumRow {
  artist: string;
  album: string;
  tracks?: number;
  cover_track_id?: number | null;
  artwork?: string | null;
  type?: string;
  favorited?: boolean;
  cosine?: number | null;
}

export interface ArtistsReply {
  artists: ArtistRow[];
  count: number;
  total: number;
}

export interface AlbumsReply {
  albums: AlbumRow[];
  count: number;
  total: number;
}

export interface LibraryPage {
  tracks: Track[];
  total: number;
}

export interface Mix {
  kind: string;
  name?: string | null;
  title?: string | null;
  subtitle?: string | null;
  tracks?: number;
  cover_track_id?: number | null;
  highlight?: boolean;
  stale?: boolean;
  today?: boolean;
  ready?: boolean;
  generated_at?: string | null;
  special?: string | null;
  playlist_id?: number | null;
}

export interface MixesReply {
  mixes: Mix[];
  hint?: string | null;
  today_weekday?: string | null;
}

export interface MixTracks {
  kind: string;
  name: string;
  tracks: Track[];
  count: number;
}

export interface FavoriteEntry {
  type?: string;
  track_id: number;
  track?: Track | null;
  artist?: string | null;
  title?: string | null;
  duration?: number | null;
  position?: number | null;
}

export interface FavoritesReply {
  tracks: FavoriteEntry[];
  artists: ArtistRow[];
  albums: AlbumRow[];
  ids?: number[];
  count?: number;
  counts?: { tracks: number; artists: number; albums: number };
}

export interface FavoriteReply {
  ok?: boolean;
  favorited: boolean;
  type?: string;
  track_id?: number | null;
  artist?: string | null;
  album?: string | null;
  count?: number;
  counts?: { tracks: number; artists: number; albums: number };
}

export interface LaterEntry {
  track_id: number;
  artist?: string | null;
  title?: string | null;
  duration?: number | null;
  position?: number | null;
  stream?: Track | null;
}

export interface LaterReply {
  tracks: LaterEntry[];
  count?: number;
}

/** One listening event from GET /api/history; `ts` is an RFC3339 UTC instant. */
export interface HistoryEvent {
  id: number;
  ts: string;
  track_id: number;
  title?: string;
  artist?: string;
  album?: string;
  action: string;
  source?: string | null;
  reason?: string | null;
  position_sec?: number | null;
  duration_sec?: number | null;
  listened_sec?: number | null;
}

export interface HistoryReply {
  from?: string;
  to?: string;
  truncated?: boolean;
  events: HistoryEvent[];
}

export interface PlaylistItem {
  item_id: string;
  track_id: number;
  artist?: string | null;
  title?: string | null;
  album?: string | null;
  duration?: number | null;
  position?: number | null;
  unresolved?: boolean;
  unresolved_artist?: string | null;
  unresolved_title?: string | null;
}

export interface Playlist {
  id: number;
  name: string;
  description?: string;
  type?: string;
  kind?: string;
  track_count?: number;
  cover_track_id?: number | null;
  cover_artwork?: string | null;
  sort_mode?: string;
  rule_json?: string;
  allow_duplicates?: boolean;
  tracks?: PlaylistItem[];
}

export interface PlaylistsReply {
  playlists: Playlist[];
}

export interface FavoriteRecommendations {
  ok?: boolean;
  tracks: Track[];
  artists: ArtistRow[];
  albums: AlbumRow[];
  empty?: boolean;
  hint?: string | null;
  explanation?: string | null;
  based_on?: unknown;
}

export interface SimilarArtistsReply {
  seed?: string;
  artists: ArtistRow[];
}

export interface PlaybackStateDto {
  session_id?: string;
  track_id?: number;
  position_sec?: number;
  listened_sec?: number;
  playing?: boolean;
  client_id?: string;
  updated_at?: string;
}

export interface PlaybackStateReply {
  ok?: boolean;
  state?: PlaybackStateDto | null;
  track?: Track | null;
}

export interface JobReply {
  id?: number;
  job_id?: number;
  status?: string;
  error?: string | null;
}

export interface OkReply {
  ok: boolean;
  count?: number | null;
}

export interface PlaylistAddReply {
  ok?: boolean;
  added: number;
  skipped: number;
  item_id?: string | null;
}

// ---------- Tauri command argument shapes (camelCase over the wire) ----------

export interface LibraryQueryArgs {
  q?: string;
  sort?: string;
  seed?: number;
  offset?: number;
  limit?: number;
  artist?: string;
  album?: string;
  favOnly?: boolean;
}

export interface PagedQueryArgs {
  q?: string;
  sort?: string;
  seed?: number;
  offset?: number;
  limit?: number;
}

export interface AlbumsQueryArgs {
  artist?: string;
  /** "collections" — albums the artist appears on without owning them (the artist-page collections shelf). */
  kind?: string;
  q?: string;
  sort?: string;
  seed?: number;
  offset?: number;
  limit?: number;
}

export interface PlayListArgs {
  trackIds: number[];
  startIndex?: number;
  name?: string;
}

export interface RadioArgs {
  seedTrackId?: number;
  seedArtist?: string;
  seedAlbum?: string;
  station?: string;
}

export interface QueueAddArgs {
  trackIds?: number[];
  trackId?: number;
  artist?: string;
  album?: string;
  position?: "next" | "end";
}

export interface FavoriteToggleArgs {
  type: "track" | "artist" | "album";
  trackId?: number;
  artist?: string;
  album?: string;
}

export interface ServerSettingsReply {
  running?: { addr?: string; public_base_url?: string; library?: string };
  saved?: { addr?: string; public_base_url?: string; library?: string };
  restart_pending?: boolean;
  restart_supported?: boolean;
}

// ---------- Tauri app DTOs (camelCase) ----------

export type CloseBehavior = "tray" | "quit";
export type Locale = "en" | "ru";

export interface Settings {
  server_url: string;
  device_name: string;
  client_id: string;
  session_id?: string | null;
  close_behavior: CloseBehavior;
  notifications: boolean;
  language?: Locale | null;
  volume: number;
  muted: boolean;
  last_username?: string | null;
  control_port: number;
  control_enabled: boolean;
  // Rust-side extras: echoed back unchanged on settings_update so they
  // survive the round trip (Rust deserializes with #[serde(default)]).
  mpv_path?: string | null;
  device_expires_at?: string | null;
  device_profile?: string | null;
  username?: string | null;
}

/** Live state of the localhost control endpoint (`control_status` command). */
export interface ControlStatusDto {
  enabled: boolean;
  port: number;
  running: boolean;
  error?: string | null;
}

export interface AppStatus {
  connected: boolean;
  server_url: string;
  needs_auth: boolean;
  auth_message?: string | null;
  settings: Settings;
  device_expires_at?: string | null;
  device_profile?: string | null;
  username?: string | null;
  about: AboutInfo;
  engine_available: boolean;
  engine_name: string;
}

export interface LogsInfo {
  path: string;
  dir: string;
}

export interface AboutInfo {
  app_version: string;
  bundle_id: string;
  build_number: number;
  build_commit: string;
  build_epoch: number;
  mpv_path?: string | null;
  mpv_version?: string | null;
  mpv_license: string;
  mpv_source_url: string;
}

export interface UpdateInfo {
  channel: string;
  available: boolean;
  current_build: number;
  latest_build: number | null;
  latest_published_epoch: number | null;
  release_url: string;
  download_url: string | null;
  app_version: string;
}

/** Outcome of `install_update` (see components/update-offer.ts). */
export interface UpdateInstallReply {
  restart_required: boolean;
  app_closing: boolean;
}

export interface ConnectReply {
  connected: boolean;
  device_expires_at?: string | null;
  device_profile?: string | null;
  multi_user?: boolean;
}

export interface ConnectArgs {
  mode: "token" | "password" | "userpass";
  serverUrl: string;
  token?: string;
  password?: string;
  username?: string;
  profileId?: string;
}

export interface PlayerState {
  current: Track | null;
  queue: Track[];
  tracks: Track[] | null;
  sessionId: string | null;
  mode: string;
  fixed: boolean;
  ended: boolean;
  isPlaying: boolean;
  busy: boolean;
  position: number;
  duration: number;
  volume: number;
  muted: boolean;
  anchor: RadioAnchor | null;
  stationName: string | null;
  rating: string | null;
  error: string | null;
  maturity: string | null;
  owned: boolean;
  engineAvailable: boolean;
}

export interface PositionEvent {
  position: number;
  duration: number;
  playing: boolean;
}

export interface ServerStatusEvent {
  online: boolean;
  message?: string | null;
}

export interface AuthRequiredEvent {
  message?: string | null;
}

export interface ApiErrorShape {
  code?: string;
  message?: string;
  status?: number | null;
}

export interface TrackListOptions {
  tracks: Track[];
  onPlay: (index: number) => void;
  activeKey?: number | null;
  playing?: boolean;
  showAlbum?: boolean;
  compact?: boolean;
  showIndex?: boolean;
  contextTrack?: (track: Track, index: number) => ContextItem[];
  removeAction?: (track: Track, index: number) => void;
  /** Heart buttons follow the store's favoriteTrackIds live; no option needed. */
  onToggleLike?: (track: Track) => void;
  ratings?: Record<string, string>;
  onRate?: (track: Track, kind: "like" | "dislike") => void;
  onEndReached?: () => void;
  loadingMore?: boolean;
}

export interface ContextItem {
  /** Internal marker for callers filtering menus; never rendered. */
  id?: string;
  /** Required for action items; omitted on separator items. */
  label?: string;
  icon?: string;
  danger?: boolean;
  separator?: boolean;
  action?: () => void;
}
