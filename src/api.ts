// The only bridge between the webview and the Rust core. Every server call
// goes through a typed `invoke` wrapper here; the webview never talks HTTP to
// the musik server directly (CORS + token secrecy — see PLAN.md §3/§4).
//
// Command argument names are camelCase (Tauri default); struct arguments use
// the camelCase serde renames declared in commands.rs. Server pass-through
// models stay snake_case, mirroring the Go server DTOs (types.ts).

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { t } from "./i18n";
import type {
  AboutInfo,
  AlbumsQueryArgs,
  AlbumsReply,
  AppStatus,
  ArtistsReply,
  AuthRequiredEvent,
  ConnectArgs,
  ConnectReply,
  ControlStatusDto,
  FavoriteRecommendations,
  FavoriteReply,
  FavoriteToggleArgs,
  FavoritesReply,
  Health,
  HistoryReply,
  JobReply,
  LaterReply,
  LibraryPage,
  LibraryQueryArgs,
  LogsInfo,
  MixTracks,
  MixesReply,
  OkReply,
  PagedQueryArgs,
  PlaybackStateReply,
  PlayListArgs,
  PlayerState,
  Playlist,
  PlaylistAddReply,
  PlaylistsReply,
  PositionEvent,
  QueueAddArgs,
  RadioArgs,
  ServerStatusEvent,
  Settings,
  SimilarArtistsReply,
  Track,
  UpdateInfo,
  UpdateInstallReply,
} from "./types";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/** Serialized shape of the Rust `AppError` that crosses the command boundary. */
export interface AppErrorShape {
  code: string;
  message: string;
  status?: number | null;
}

export function toAppError(err: unknown): AppErrorShape {
  if (err && typeof err === "object") {
    const shaped = err as Record<string, unknown>;
    if (typeof shaped.code === "string" || typeof shaped.message === "string") {
      return {
        code: typeof shaped.code === "string" ? shaped.code : "",
        message: typeof shaped.message === "string" ? shaped.message : "",
        status: typeof shaped.status === "number" ? shaped.status : null,
      };
    }
  }
  return { code: "unknown", message: err === undefined || err === null ? "" : String(err), status: null };
}

const ERROR_KEY_BY_CODE: Record<string, string> = {
  auth: "error.auth",
  network: "error.network",
  rate_limited: "error.rateLimited",
  not_found: "error.notFound",
  session_not_found: "error.notFound",
  conflict: "error.conflict",
  no_session: "error.noSession",
  bad_url: "error.url",
};

/**
 * Map a rejected command error to an i18n key (or a raw message when the
 * server sent one). Mirrors `error_key` in the Rust `state.rs`.
 */
export function errorKey(err: unknown): string {
  const shaped = toAppError(err);
  if (shaped.code === "auth" || shaped.status === 401) return "error.auth";
  const mapped = ERROR_KEY_BY_CODE[shaped.code];
  if (mapped) return mapped;
  if (shaped.message.trim()) return shaped.message;
  return "error.generic";
}

/** Localized text for a command error. */
export function errorMessage(err: unknown): string {
  return t(errorKey(err));
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

export const api = {
  // Connection & status
  status: (): Promise<AppStatus> => invoke("app_status"),
  connect: (args: ConnectArgs): Promise<ConnectReply> => invoke("app_connect", { args }),
  disconnect: (): Promise<void> => invoke("app_disconnect"),
  health: (): Promise<Health> => invoke("app_health"),
  probeServer: (serverUrl: string): Promise<Health> => invoke("app_probe_server", { serverUrl }),

  // Window controls (frameless window; the topbar hosts the buttons)
  windowMinimize: (): Promise<void> => invoke("window_minimize"),
  /** Returns the new maximized state (for the button icon). */
  windowToggleMaximize: (): Promise<boolean> => invoke("window_toggle_maximize"),
  windowClose: (): Promise<void> => invoke("window_close"),

  // Settings & about
  settingsGet: (): Promise<Settings> => invoke("settings_get"),
  settingsUpdate: (settings: Settings): Promise<Settings> =>
    invoke("settings_update", { settings }),
  controlStatus: (): Promise<ControlStatusDto> => invoke("control_status"),
  aboutGet: (): Promise<AboutInfo> => invoke("about_get"),

  // Diagnostics & logs (file owned by the Rust core, see logging.rs)
  logFrontend: (level: string, message: string): Promise<void> =>
    invoke("log_frontend", { level, message }),
  logsInfo: (): Promise<LogsInfo> => invoke("logs_info"),
  logsTail: (maxBytes?: number): Promise<string> => invoke("logs_tail", { maxBytes }),
  openLogsDir: (): Promise<void> => invoke("open_logs_dir"),

  // Updates (GitHub nightly releases per platform)
  checkForUpdates: (): Promise<UpdateInfo> => invoke("check_for_updates"),
  openReleaseUrl: (url: string): Promise<void> => invoke("open_release_url", { url }),
  installUpdate: (url: string): Promise<UpdateInstallReply> => invoke("install_update", { url }),
  exitApp: (): Promise<void> => invoke("exit_app"),
  restartApp: (): Promise<void> => invoke("restart_app"),

  // Library browsing
  library: (query: LibraryQueryArgs): Promise<LibraryPage> =>
    invoke("library_query", { query }),
  artists: (query: PagedQueryArgs): Promise<ArtistsReply> => invoke("artists_query", { query }),
  albums: (query: AlbumsQueryArgs): Promise<AlbumsReply> => invoke("albums_query", { query }),
  track: (id: number): Promise<Track> => invoke("track_get", { id }),
  similarArtists: (artist: string): Promise<SimilarArtistsReply> =>
    invoke("similar_artists", { artist }),
  favoriteRecommendations: (): Promise<FavoriteRecommendations> =>
    invoke("favorite_recommendations"),
  artworkUrl: (path: string): Promise<string | null> => invoke("artwork_url", { path }),

  // Mixes
  mixes: (): Promise<MixesReply> => invoke("mixes_list"),
  mixTracks: (kind: string): Promise<MixTracks> => invoke("mix_tracks", { kind }),
  mixPlay: (kind: string, startTrackId?: number, startIndex?: number): Promise<void> =>
    invoke("mix_play", { kind, startTrackId, startIndex }),
  mixPackEnqueue: (): Promise<JobReply> => invoke("mix_pack_enqueue"),

  // Playback: start sessions
  playTrack: (trackId: number): Promise<void> => invoke("play_track", { trackId }),
  playList: (args: PlayListArgs): Promise<void> => invoke("play_list", { args }),
  playAlbum: (artist: string, album: string): Promise<void> =>
    invoke("play_album", { artist, album }),
  playArtist: (artist: string): Promise<void> => invoke("play_artist", { artist }),
  radioStart: (args: RadioArgs): Promise<void> => invoke("radio_start", { args }),
  radioTune: (proximity: string): Promise<void> => invoke("radio_tune", { proximity }),
  sessionStart: (seedTrackId?: number): Promise<void> =>
    invoke("session_start", { seedTrackId }),

  // Playback: player bar
  playerState: (): Promise<PlayerState> => invoke("player_state"),
  playerPlay: (): Promise<void> => invoke("player_play"),
  playerPause: (): Promise<void> => invoke("player_pause"),
  playerToggle: (): Promise<void> => invoke("player_toggle"),
  playerNext: (): Promise<void> => invoke("player_next"),
  playerPrevious: (): Promise<void> => invoke("player_previous"),
  playerSeek: (position: number): Promise<void> => invoke("player_seek", { position }),
  playerVolume: (volume: number): Promise<number> => invoke("player_volume", { volume }),
  playerMute: (muted?: boolean): Promise<boolean> => invoke("player_mute", { muted }),
  playerLike: (): Promise<void> => invoke("player_like"),
  playerDislike: (): Promise<void> => invoke("player_dislike"),
  playerRestore: (): Promise<void> => invoke("player_restore"),
  playerSyncNow: (): Promise<void> => invoke("player_sync_now"),
  playerDismissError: (): Promise<void> => invoke("player_dismiss_error"),
  playbackStateGet: (): Promise<PlaybackStateReply> => invoke("playback_state_get"),

  // Queue & session navigation
  queueAdd: (args: QueueAddArgs): Promise<void> => invoke("queue_add", { args }),
  queueRemove: (index: number): Promise<void> => invoke("queue_remove", { index }),
  sessionJump: (index?: number, trackId?: number): Promise<void> =>
    invoke("session_jump", { index, trackId }),

  // Favorites
  favoritesList: (): Promise<FavoritesReply> => invoke("favorites_list"),
  favoriteToggle: (args: FavoriteToggleArgs): Promise<FavoriteReply> =>
    invoke("favorite_toggle", { args }),

  // Listen Later
  laterList: (): Promise<LaterReply> => invoke("later_list"),
  laterAdd: (trackId: number): Promise<OkReply> => invoke("later_add", { trackId }),
  laterRemove: (trackId: number): Promise<OkReply> => invoke("later_remove", { trackId }),

  // Listening history (from/to are UTC RFC3339 instants of local days)
  history: (from: string, to: string, limit?: number): Promise<HistoryReply> =>
    invoke("history", { from, to, limit }),

  // Playlists
  playlistsList: (): Promise<PlaylistsReply> => invoke("playlists_list"),
  playlistGet: (id: number): Promise<Playlist> => invoke("playlist_get", { id }),
  playlistCreate: (name: string, description?: string): Promise<Playlist> =>
    invoke("playlist_create", { name, description }),
  playlistUpdate: (
    id: number,
    name: string,
    description?: string,
    sortMode?: string,
    allowDuplicates?: boolean,
  ): Promise<Playlist> =>
    invoke("playlist_update", { id, name, description, sortMode, allowDuplicates }),
  playlistDelete: (id: number): Promise<OkReply> => invoke("playlist_delete", { id }),
  playlistAddTracks: (id: number, trackIds: number[]): Promise<PlaylistAddReply> =>
    invoke("playlist_add_tracks", { id, trackIds }),
  playlistRemoveTrack: (id: number, itemId: string): Promise<OkReply> =>
    invoke("playlist_remove_track", { id, itemId }),
  playlistReorder: (id: number, itemIds: string[]): Promise<Playlist> =>
    invoke("playlist_reorder", { id, itemIds }),
  playlistDuplicate: (id: number): Promise<Playlist> => invoke("playlist_duplicate", { id }),
  playlistFromQueue: (id: number): Promise<Playlist> => invoke("playlist_from_queue", { id }),
  playlistFromFavorites: (name?: string): Promise<Playlist> =>
    invoke("playlist_from_favorites", { name }),
  playlistFromLater: (name?: string): Promise<Playlist> => invoke("playlist_from_later", { name }),
  playlistPlay: (id: number, startIndex?: number, startTrackId?: number): Promise<void> =>
    invoke("playlist_play", { id, startIndex, startTrackId }),
  playlistRadio: (id: number): Promise<void> => invoke("playlist_radio", { id }),
};

// ---------------------------------------------------------------------------
// Events (Rust → webview)
// ---------------------------------------------------------------------------

function subscribe<T>(event: string, callback: (payload: T) => void): Promise<UnlistenFn> {
  // Tauri's `listen` delivers an `Event<T>` wrapper ({ payload, id, ... }) —
  // unwrap it or callers get the wrapper object instead of the payload.
  return listen<T>(event, (wrapped) => callback(wrapped.payload));
}

export const events = {
  onPlayerState: (callback: (state: PlayerState) => void): Promise<UnlistenFn> =>
    subscribe<PlayerState>("player://state", callback),
  onPosition: (callback: (position: PositionEvent) => void): Promise<UnlistenFn> =>
    subscribe<PositionEvent>("player://position", callback),
  onTrack: (callback: (track: Track | null) => void): Promise<UnlistenFn> =>
    subscribe<Track | null>("player://track", callback),
  onServerStatus: (callback: (status: ServerStatusEvent) => void): Promise<UnlistenFn> =>
    subscribe<ServerStatusEvent>("server://status", callback),
  onAuthRequired: (callback: (event: AuthRequiredEvent) => void): Promise<UnlistenFn> =>
    subscribe<AuthRequiredEvent>("auth://required", callback),
};