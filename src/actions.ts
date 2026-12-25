// Shared user actions (track/album/artist menus, like toggles, playlist
// adds). Every action funnels errors into toasts; state caches (favorites,
// later) are refreshed optimistically after successful mutations.

import { api, errorKey } from "./api";
import { t } from "./i18n";
import { primaryArtist, trackKey, albumOwner } from "./lib/format";
import {
  app,
  navigate,
  refreshFavoriteIds,
  refreshLaterIds,
  loadPlaylists,
} from "./app-state";
import type { ContextItem, Track } from "./types";
import { openPlaylistPicker } from "./components/playlist-picker";
import { promptDialog, confirmDialog } from "./components/modal";
import { toast } from "./components/toast";

function fail(err: unknown): void {
  toast(t("track.actionFailed", { error: t(errorKey(err)) }), { error: true });
}

export async function toggleFavoriteTrack(track: Track): Promise<void> {
  const id = trackKey(track);
  if (id <= 0) return;
  const liked = app.get().favoriteTrackIds?.includes(id) ?? false;
  try {
    await api.favoriteToggle({ type: "track", trackId: id });
    toast(t(liked ? "track.unfavorited" : "track.favorited"));
    await refreshFavoriteIds();
  } catch (err) {
    fail(err);
  }
}

export async function toggleFavoriteArtist(artist: string): Promise<void> {
  if (!artist.trim()) return;
  try {
    await api.favoriteToggle({ type: "artist", artist });
    toast(t("track.favorited"));
    await refreshFavoriteIds();
  } catch (err) {
    fail(err);
  }
}

export async function toggleFavoriteAlbum(artist: string, album: string): Promise<void> {
  if (!artist.trim() || !album.trim()) return;
  try {
    await api.favoriteToggle({ type: "album", artist, album });
    toast(t("track.favorited"));
    await refreshFavoriteIds();
  } catch (err) {
    fail(err);
  }
}

export async function toggleLaterTrack(track: Track): Promise<void> {
  const id = trackKey(track);
  if (id <= 0) return;
  const inLater = app.get().laterTrackIds?.includes(id) ?? false;
  try {
    if (inLater) await api.laterRemove(id);
    else await api.laterAdd(id);
    toast(t(inLater ? "track.removedFromLater" : "track.savedToLater"));
    await refreshLaterIds();
  } catch (err) {
    fail(err);
  }
}

export async function playNext(track: Track): Promise<void> {
  const id = trackKey(track);
  if (id <= 0) return;
  try {
    await api.queueAdd({ trackId: id, position: "next" });
    toast(t("track.addedNext"));
  } catch (err) {
    fail(err);
  }
}

export async function addToQueueEnd(track: Track): Promise<void> {
  const id = trackKey(track);
  if (id <= 0) return;
  try {
    await api.queueAdd({ trackId: id, position: "end" });
    toast(t("track.addedToQueue"));
  } catch (err) {
    fail(err);
  }
}

export async function enqueueTracks(trackIds: number[]): Promise<void> {
  if (trackIds.length === 0) return;
  try {
    await api.queueAdd({ trackIds, position: "end" });
    toast(t("track.addedToQueue"));
  } catch (err) {
    fail(err);
  }
}

export async function playTracks(trackIds: number[], startIndex = 0): Promise<void> {
  if (trackIds.length === 0) {
    toast(t("track.noPlayable"), { error: true });
    return;
  }
  try {
    await api.playList({ trackIds, startIndex });
  } catch (err) {
    fail(err);
  }
}

export async function playAlbum(artist: string, album: string): Promise<void> {
  try {
    await api.playAlbum(artist, album);
  } catch (err) {
    fail(err);
  }
}

export async function playArtist(artist: string): Promise<void> {
  try {
    await api.playArtist(artist);
  } catch (err) {
    fail(err);
  }
}

export async function radioFromTrack(track: Track): Promise<void> {
  const id = trackKey(track);
  if (id <= 0) return;
  try {
    await api.radioStart({ seedTrackId: id });
    navigate({ view: "radio" });
  } catch (err) {
    fail(err);
  }
}

export async function radioFromArtist(artist: string): Promise<void> {
  if (!artist.trim()) return;
  try {
    await api.radioStart({ seedArtist: artist });
    navigate({ view: "radio" });
  } catch (err) {
    fail(err);
  }
}

export async function radioFromAlbum(artist: string, album: string): Promise<void> {
  if (!artist.trim() || !album.trim()) return;
  try {
    await api.radioStart({ seedArtist: artist, seedAlbum: album });
    navigate({ view: "radio" });
  } catch (err) {
    fail(err);
  }
}

// ----- playlists -----

export async function createPlaylist(name: string): Promise<void> {
  try {
    await api.playlistCreate(name);
    toast(t("playlist.created", { name }));
    await loadPlaylists();
  } catch (err) {
    fail(err);
  }
}

export function createPlaylistDialog(): void {
  void promptDialog({
    title: t("playlist.create"),
    label: t("playlist.name"),
    placeholder: t("playlist.namePlaceholder"),
    confirmLabel: t("common.create"),
    validate: (value) => (value ? null : t("playlist.nameRequired")),
  }).then((name) => {
    if (name) void createPlaylist(name);
  });
}

export async function addTracksToPlaylist(playlistId: number, trackIds: number[]): Promise<void> {
  if (trackIds.length === 0) return;
  try {
    const reply = await api.playlistAddTracks(playlistId, trackIds);
    toast(t("playlist.addedCount", { n: reply.added }));
  } catch (err) {
    fail(err);
  }
}

/** Modal picker: pick an existing playlist or create a new one, then add. */
export function addTracksToPlaylistPicker(trackIds: number[]): void {
  if (trackIds.length === 0) {
    toast(t("track.noPlayable"), { error: true });
    return;
  }
  openPlaylistPicker((playlistId, newName) => {
    void addTracksToPlaylist(playlistId, trackIds);
    void newName;
  });
}

export async function removeTrackFromPlaylist(
  playlistId: number,
  itemId: string,
  onDone: () => void,
): Promise<void> {
  try {
    await api.playlistRemoveTrack(playlistId, itemId);
    onDone();
  } catch (err) {
    fail(err);
  }
}

export async function deletePlaylist(id: number, name: string, onDone: () => void): Promise<void> {
  const confirmed = await confirmDialog({
    title: t("playlist.deleteConfirmTitle"),
    body: t("playlist.deleteConfirmBody", { name }),
    confirmLabel: t("common.delete"),
    danger: true,
  });
  if (!confirmed) return;
  try {
    await api.playlistDelete(id);
    toast(t("playlist.deleted"));
    await loadPlaylists();
    onDone();
  } catch (err) {
    fail(err);
  }
}

export async function renamePlaylist(id: number, currentName: string, onDone: () => void): Promise<void> {
  const name = await promptDialog({
    title: t("common.rename"),
    label: t("playlist.name"),
    value: currentName,
    confirmLabel: t("common.save"),
    validate: (value) => (value ? null : t("playlist.nameRequired")),
  });
  if (!name || name === currentName) return;
  try {
    await api.playlistUpdate(id, name);
    toast(t("playlist.updated"));
    await loadPlaylists();
    onDone();
  } catch (err) {
    fail(err);
  }
}

export async function duplicatePlaylist(id: number): Promise<void> {
  try {
    await api.playlistDuplicate(id);
    toast(t("playlist.duplicated"));
    await loadPlaylists();
  } catch (err) {
    fail(err);
  }
}

// ----- context menus -----

export interface TrackMenuContext {
  /** Extra items at the top (playlist remove/move inside a playlist view). */
  leading?: ContextItem[];
}

/**
 * The standard track context menu. Item `id`s are internal markers for
 * callers that build their own menus, never shown in the UI.
 */
export function trackMenuItems(track: Track, ctx?: TrackMenuContext): ContextItem[] {
  const id = trackKey(track);
  const artist = primaryArtist(track);
  const album = track.album?.trim() ?? "";
  const albumArtist = albumOwner(track);
  const items: ContextItem[] = [];

  items.push({
    id: "play",
    label: t("common.play"),
    icon: "play",
    action: () => void playTracks([id], 0),
  });
  items.push({
    id: "queue-next",
    label: t("track.playNext"),
    icon: "arrowUp",
    action: () => void playNext(track),
  });
  items.push({
    id: "queue-end",
    label: t("track.addToQueue"),
    icon: "plus",
    action: () => void addToQueueEnd(track),
  });
  items.push({
    id: "to-playlist",
    label: t("track.addToPlaylist"),
    icon: "list",
    action: () => addTracksToPlaylistPicker([id]),
  });
  items.push({ separator: true });

  const inLater = app.get().laterTrackIds?.includes(id) ?? false;
  items.push({
    id: "later",
    label: inLater ? t("track.removeLater") : t("track.addLater"),
    icon: "clock",
    action: () => void toggleLaterTrack(track),
  });
  const liked = app.get().favoriteTrackIds?.includes(id) ?? false;
  items.push({
    id: "favorite",
    label: liked ? t("track.unfavorite") : t("track.favorite"),
    icon: "heart",
    action: () => void toggleFavoriteTrack(track),
  });
  items.push({ separator: true });

  items.push({
    id: "radio-track",
    label: t("track.radioTrack"),
    icon: "radio",
    action: () => void radioFromTrack(track),
  });
  if (artist) {
    items.push({
      id: "radio-artist",
      label: t("track.radioArtist"),
      icon: "radio",
      action: () => void radioFromArtist(artist),
    });
    if (album) {
      items.push({
        id: "radio-album",
        label: t("track.radioAlbum"),
        icon: "radio",
        action: () => void radioFromAlbum(albumArtist || artist, album),
      });
    }
  }
  if (album && albumArtist) {
    items.push({
      id: "go-album",
      label: t("track.goAlbum"),
      icon: "disc",
      action: () => navigate({ view: "album", artist: albumArtist, album }),
    });
  }
  if (artist) {
    items.push({
      id: "go-artist",
      label: t("track.goArtist"),
      icon: "user",
      action: () => navigate({ view: "artist", artist }),
    });
  }
  return [...(ctx?.leading ?? []), ...items];
}
