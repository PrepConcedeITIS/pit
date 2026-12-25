// Artwork loading through the authenticated `artwork_url` command (the token
// never reaches the webview). Data URLs are cached in memory; duplicate
// in-flight requests are deduplicated.

import { api } from "../api";
import { trackKey } from "../lib/format";
import type { Track } from "../types";
import { el } from "./dom";
import { icon, type IconName } from "./icons";

const CACHE_LIMIT = 500;
const cache = new Map<string, string | null>();
const inflight = new Map<string, Promise<string | null>>();

/** The server artwork path for a track (its own path, else its cover id). */
export function artworkPathForTrack(track: Track | null | undefined): string | null {
  if (!track) return null;
  if (track.artwork) return track.artwork;
  const key = trackKey(track);
  return key > 0 ? `/api/artwork/${key}` : null;
}

/** Artwork path from a bare cover track id (albums, artists, mixes). */
export function artworkPathForCoverId(coverTrackId: number | null | undefined): string | null {
  if (!coverTrackId || coverTrackId <= 0) return null;
  return `/api/artwork/${coverTrackId}`;
}

export function loadArtwork(path: string): Promise<string | null> {
  const cached = cache.get(path);
  if (cached !== undefined) return Promise.resolve(cached);
  const pending = inflight.get(path);
  if (pending) return pending;
  const promise = api
    .artworkUrl(path)
    .then(
      (url) => {
        cache.set(path, url ?? null);
        inflight.delete(path);
        trimCache();
        return url ?? null;
      },
      () => {
        cache.set(path, null);
        inflight.delete(path);
        return null;
      },
    );
  inflight.set(path, promise);
  return promise;
}

function trimCache(): void {
  while (cache.size > CACHE_LIMIT) {
    const oldest = cache.keys().next().value;
    if (oldest === undefined) break;
    cache.delete(oldest);
  }
}

export interface ArtworkOptions {
  /** Explicit server artwork path; wins over `track`. */
  path?: string | null;
  track?: Track | null;
  /** Wrapper class, e.g. `track-art`, `player-art`, `card-art`. */
  className?: string;
  /** Placeholder icon shown while loading or when there is no artwork. */
  icon?: IconName;
}

/**
 * A square artwork box: placeholder icon immediately, `<img>` with the data
 * URL once loaded. Never fails visibly — no artwork just keeps the icon.
 */
export function artworkImg(opts: ArtworkOptions): HTMLElement {
  const wrapper = el("div", { class: opts.className ?? "track-art" });
  wrapper.appendChild(icon(opts.icon ?? "music"));
  const path = opts.path ?? artworkPathForTrack(opts.track);
  if (!path) return wrapper;
  void loadArtwork(path).then((url) => {
    if (!url) return;
    wrapper.replaceChildren(el("img", { src: url, alt: "" }));
  });
  return wrapper;
}