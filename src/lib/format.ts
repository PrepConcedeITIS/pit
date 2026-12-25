import type { Locale, PlaylistItem, Track } from "../types";

export function trackKey(track: Track): number {
  return track.id && track.id > 0 ? track.id : track.track_id && track.track_id > 0 ? track.track_id : 0;
}

export function trackTitle(track: Track): string {
  const title = track.title?.trim();
  return title ? title : "—";
}

// Mirrors the web player's artist-credit rules (player/internal/static/app.js
// `splitArtists`, which in turn mirrors the server's
// scanner/collaborators.py `split_collaborators`). Collaborator segments are
// parsed once at scan time and delivered by the API (`track.artists`); the
// raw credit string is only re-split as a fallback for payloads that carry
// no segments (e.g. the now-playing track). Only explicit separators split a
// credit: a slash or semicolon between names, or a feat./ft. marker (with
// surrounding spaces, so "Fitz" is never cut). "&" and the Russian "и" are
// deliberately NOT separators — they belong to many band names ("Simon &
// Garfunkel", "Король и Шут").
const ARTIST_SEP_RE = /\s*[/;]\s*|\s+(?:feat\.?|ft\.?)\s+/i;

/** Split a raw artist credit into individual names (web-player rules). */
export function splitArtists(credit: string): string[] {
  const whole = credit.trim();
  if (!whole) return [];
  const parts = whole.split(ARTIST_SEP_RE).map((s) => s.trim()).filter(Boolean);
  if (parts.length < 2) return [whole];
  const out: string[] = [];
  const seen = new Set<string>();
  for (const p of parts) {
    const key = p.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(p);
  }
  return out;
}

/** All artists credited on a track, in order. */
export function trackArtists(track: Track): string[] {
  const list = Array.isArray(track.artists)
    ? track.artists.map((s) => String(s ?? "").trim()).filter(Boolean)
    : [];
  if (list.length) return list;
  return splitArtists(track.artist ?? "");
}

/** Single-line rendering of the credit ("A, B"); "—" when uncredited. */
export function trackArtist(track: Track): string {
  const names = trackArtists(track);
  if (names.length) return names.join(", ");
  return "—";
}

/** The single main artist behind a track (for links and radio seeds). */
export function primaryArtist(track: Track): string {
  return trackArtists(track)[0] ?? "";
}

/** Who "owns" the album column of a track row (album_artist when present). */
export function albumOwner(track: Track): string {
  const owner = track.album_artist?.trim();
  if (owner) return owner;
  return primaryArtist(track);
}

export function trackDuration(track: Track): number {
  const d = track.duration;
  return typeof d === "number" && Number.isFinite(d) && d > 0 ? d : 0;
}

/** The numeric track id behind a server artwork path such as `/api/artwork/42`. */
export function artworkIdFromPath(path: string | null | undefined): number | null {
  if (!path) return null;
  const match = /\/api\/(?:artwork|artist-photos)\/(\d+)/.exec(path);
  if (!match) return null;
  const id = Number.parseInt(match[1], 10);
  return Number.isFinite(id) && id > 0 ? id : null;
}

export function trackArtworkId(track: Track): number | null {
  if (track.artwork) {
    const id = artworkIdFromPath(track.artwork);
    if (id) return id;
  }
  if (track.album && track.album_artist) {
    // Cover is carried by the track id on the server; callers still get the track's own id.
  }
  const key = trackKey(track);
  return key > 0 ? key : null;
}

export function playlistItemToTrack(item: PlaylistItem): Track {
  return {
    id: item.track_id,
    track_id: item.track_id,
    artist: item.artist ?? item.unresolved_artist ?? "",
    title: item.title ?? item.unresolved_title ?? "",
    album: item.album ?? "",
    duration: item.duration ?? 0,
    ready: !item.unresolved && item.track_id > 0,
  };
}

export function formatTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "0:00";
  const total = Math.floor(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function formatDuration(seconds: number, locale: Locale): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "0";
  const total = Math.round(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.round((total % 3600) / 60);
  if (h > 0) {
    return locale === "ru" ? `${h} ч ${m} мин` : `${h} hr ${m} min`;
  }
  if (m > 0) {
    return locale === "ru" ? `${m} мин` : `${m} min`;
  }
  return locale === "ru" ? `${total} сек` : `${total} sec`;
}

/** Maps the server's queue `source` keys to i18n keys (docs/API.md §Сессия). */
export const SOURCE_LABEL_KEYS: Record<string, string> = {
  exploit: "source.exploit",
  transition: "source.transition",
  explore: "source.explore",
  explore_adjacent: "source.explore_adjacent",
  resurface: "source.resurface",
  new_in_library: "source.new_in_library",
  wildcard: "source.wildcard",
  manual: "source.manual",
  radio_start: "source.radio_start",
  refill: "source.refill",
};

export function sourceLabelKey(source: string | null | undefined): string | null {
  if (!source) return null;
  return SOURCE_LABEL_KEYS[source] ?? null;
}

export function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

export function safePosition(position: number, duration: number): number {
  const value = Number.isFinite(position) && position >= 0 ? position : 0;
  if (Number.isFinite(duration) && duration > 0) return Math.min(value, duration);
  return value;
}

export function greetingKey(date: Date): string {
  const hour = date.getHours();
  if (hour >= 5 && hour < 12) return "home.greetingMorning";
  if (hour >= 12 && hour < 18) return "home.greetingDay";
  return "home.greetingEvening";
}

export function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
}

export function normalizeArtistName(name: string): string {
  return name.trim().replace(/\s+/g, " ").toLowerCase();
}
