// Track list: virtualized rows (absolute positioning inside a spacer, the
// pattern styles.css is built for) plus a simple static variant for shelves.
// Rows show index/hover-play/EQ, artwork, title/artist, album, duration and
// action buttons; double-click plays, right-click opens the context menu.

import { app, navigate } from "../app-state";
import { t } from "../i18n";
import {
  albumOwner,
  formatTime,
  trackArtist,
  trackArtists,
  trackDuration,
  trackKey,
  trackTitle,
} from "../lib/format";
import type { ContextItem, Track, TrackListOptions } from "../types";
import { artworkImg } from "./artwork";
import { contextMenuBelow, contextMenuFromEvent } from "./context-menu";
import { el } from "./dom";
import { icon } from "./icons";

const ROW_H = 56;
const OVERSCAN = 5;
const END_REACH_PX = 240;

/** Live like state straight from the store (the heart buttons follow it). */
function isLiked(key: number): boolean {
  if (key <= 0) return false;
  return app.get().favoriteTrackIds?.includes(key) ?? false;
}

export interface TrackListHandle {
  el: HTMLElement;
  update(opts: TrackListOptions): void;
  /** Re-layout visible rows (after store changes or option updates). */
  refresh(): void;
  destroy(): void;
}

function gridClasses(opts: TrackListOptions): string {
  const parts = ["track-grid"];
  if (opts.showAlbum === false) parts.push("no-album");
  if (opts.compact) parts.push("compact");
  return parts.join(" ");
}

function buildHead(opts: TrackListOptions): HTMLElement {
  const head = el("div", { class: `track-list-head ${gridClasses(opts)}` });
  head.appendChild(el("span", { text: "#" }));
  head.appendChild(el("span", { text: t("list.title") }));
  head.appendChild(el("span", { text: t("list.artist") }));
  if (opts.showAlbum !== false && !opts.compact) {
    head.appendChild(el("span", { class: "track-head-album", text: t("list.album") }));
  }
  head.appendChild(el("span", { text: t("list.duration"), style: "text-align:right" }));
  head.appendChild(el("span"));
  return head;
}

/** Column header matching `simpleTrackList` rows (same grid classes). */
export function trackListHead(opts: TrackListOptions): HTMLElement {
  return buildHead(opts);
}

function currentTrackKey(opts: TrackListOptions): number {
  if (opts.activeKey !== undefined && opts.activeKey !== null) return opts.activeKey;
  const current = app.get().player.current;
  return current ? trackKey(current) : 0;
}

/** One track row; shared by the virtualized list and the simple shelf list. */
export function trackRowElement(track: Track, index: number, opts: TrackListOptions): HTMLElement {
  const key = trackKey(track);
  const active = key > 0 && key === currentTrackKey(opts);
  const playing = active && app.get().player.isPlaying;
  const classes = ["track-row", gridClasses(opts)];
  if (active) classes.push("active");
  if (playing) classes.push("playing");
  const row = el("div", { class: classes.join(" "), "data-id": String(key) });

  // Index cell: number → hover play button → animated EQ when playing.
  const indexCell = el("div", { class: "track-index" });
  indexCell.appendChild(el("span", { class: "num", text: String(index + 1) }));
  const playButton = el("button", { class: "play-hover", type: "button", "aria-label": t("common.play") });
  playButton.appendChild(icon("play"));
  playButton.addEventListener("click", (event) => {
    event.stopPropagation();
    opts.onPlay(index);
  });
  indexCell.appendChild(playButton);
  indexCell.appendChild(el("span", { class: "eq" }, [el("i"), el("i"), el("i")]));
  row.appendChild(indexCell);

  row.appendChild(artworkImg({ track, className: "track-art" }));

  // One link per credited artist (web-player parity): collaborators open
  // their own artist pages, separated by a middot.
  const artists = trackArtists(track);
  const artistCell = el("div", { class: "track-artist" });
  if (artists.length) {
    artists.forEach((name, i) => {
      if (i > 0) artistCell.appendChild(el("span", { class: "artist-sep", text: " · " }));
      const link = el("span", { class: "link", text: name });
      link.addEventListener("click", (event) => {
        event.stopPropagation();
        navigate({ view: "artist", artist: name });
      });
      artistCell.appendChild(link);
    });
  } else {
    artistCell.textContent = trackArtist(track);
  }
  row.appendChild(el("div", { class: "track-main" }, [
    el("div", { class: "track-title", text: trackTitle(track) }),
    artistCell,
  ]));

  const albumName = track.album?.trim() ?? "";
  const albumOwnerName = albumOwner(track);
  const albumCell = el("div", { class: "track-album" });
  if (albumName) {
    const link = el("span", { class: "link", text: albumName });
    if (albumOwnerName) {
      link.addEventListener("click", (event) => {
        event.stopPropagation();
        navigate({ view: "album", artist: albumOwnerName, album: albumName });
      });
    }
    albumCell.appendChild(link);
  }
  row.appendChild(albumCell);

  row.appendChild(el("div", { class: "track-duration", text: formatTime(trackDuration(track)) }));

  const actions = el("div", { class: "track-actions" });
  if (opts.onToggleLike && key > 0) {
    const liked = isLiked(key);
    const likeButton = el("button", {
      class: liked ? "icon-btn liked" : "icon-btn",
      type: "button",
      "data-like": "1",
      "aria-label": liked ? t("track.unfavorite") : t("track.favorite"),
    });
    likeButton.appendChild(icon("heart", { fill: liked }));
    likeButton.addEventListener("click", (event) => {
      event.stopPropagation();
      opts.onToggleLike?.(track);
    });
    actions.appendChild(likeButton);
  }
  if (opts.removeAction) {
    const removeButton = el("button", {
      class: "icon-btn visible",
      type: "button",
      "aria-label": t("track.remove"),
    });
    removeButton.appendChild(icon("x"));
    removeButton.addEventListener("click", (event) => {
      event.stopPropagation();
      opts.removeAction?.(track, index);
    });
    actions.appendChild(removeButton);
  }
  if (opts.contextTrack) {
    const moreButton = el("button", { class: "icon-btn", type: "button", "aria-label": t("track.more") });
    moreButton.appendChild(icon("more"));
    moreButton.addEventListener("click", (event) => {
      event.stopPropagation();
      const items: ContextItem[] = opts.contextTrack?.(track, index) ?? [];
      if (items.length > 0) contextMenuBelow(moreButton, items);
    });
    actions.appendChild(moreButton);
  }
  row.appendChild(actions);

  row.addEventListener("dblclick", () => opts.onPlay(index));
  if (opts.contextTrack) {
    row.addEventListener("contextmenu", (event) => {
      const items = opts.contextTrack?.(track, index) ?? [];
      if (items.length > 0) contextMenuFromEvent(event as MouseEvent, items);
    });
  }
  return row;
}

// ----- like-button sync -----
//
// Rows read their heart state live at build time, but already-mounted rows
// (static shelves, the virtualized window) must follow store changes too: one
// shared subscription updates every mounted row's like button in place when
// the favorite set changes. Armed on the first list creation, browser only.

let likeSyncArmed = false;

function syncLikeButtons(): void {
  const liked = app.get().favoriteTrackIds;
  document.querySelectorAll<HTMLElement>(".track-row[data-id]").forEach((row) => {
    const id = Number(row.dataset.id);
    if (!Number.isFinite(id) || id <= 0) return;
    const button = row.querySelector<HTMLElement>("[data-like]");
    if (!button) return;
    const isNowLiked = liked?.includes(id) ?? false;
    button.classList.toggle("liked", isNowLiked);
    button.setAttribute("aria-label", isNowLiked ? t("track.unfavorite") : t("track.favorite"));
    button.replaceChildren(icon("heart", { fill: isNowLiked }));
  });
}

function armLikeSync(): void {
  if (likeSyncArmed || typeof document === "undefined") return;
  likeSyncArmed = true;
  let last = app.get().favoriteTrackIds;
  app.subscribe((state) => {
    if (state.favoriteTrackIds === last) return;
    last = state.favoriteTrackIds;
    syncLikeButtons();
  });
}

/**
 * Static (non-virtualized) track list for shelves and search previews —
 * rows are laid out normally, no inner scrolling.
 */
export function simpleTrackList(tracks: Track[], opts: TrackListOptions): HTMLElement {
  armLikeSync();
  const host = el("div", { class: "simple-tracks" });
  tracks.forEach((track, index) => host.appendChild(trackRowElement(track, index, opts)));
  return host;
}

export function createTrackList(): TrackListHandle {
  armLikeSync();
  const host = el("div", { class: "track-list-host" });
  const scroll = el("div", { class: "track-scroll" });
  const spacer = el("div", { class: "track-spacer" });
  scroll.appendChild(spacer);
  host.appendChild(scroll);

  let head: HTMLElement | null = null;
  let opts: TrackListOptions | null = null;
  let emptyNode: HTMLElement | null = null;
  let rafPending = 0;
  let endArmed = true;
  let lastLength = -1;

  function renderRows(): void {
    if (!opts) return;
    const tracks = opts.tracks;
    spacer.style.height = `${tracks.length * ROW_H}px`;
    const scrollTop = scroll.scrollTop;
    const viewport = scroll.clientHeight || ROW_H * 10;
    const start = Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN);
    const end = Math.min(tracks.length, Math.ceil((scrollTop + viewport) / ROW_H) + OVERSCAN);
    const fragment = document.createDocumentFragment();
    for (let i = start; i < end; i += 1) {
      const row = trackRowElement(tracks[i], i, opts);
      row.style.top = `${i * ROW_H}px`;
      fragment.appendChild(row);
    }
    spacer.replaceChildren(fragment);

    if (tracks.length !== lastLength) {
      lastLength = tracks.length;
      endArmed = true;
    }
    const nearEnd =
      scrollTop + viewport >= tracks.length * ROW_H - END_REACH_PX;
    if (nearEnd && endArmed && !opts.loadingMore && opts.onEndReached && tracks.length > 0) {
      endArmed = false;
      opts.onEndReached();
    }
  }

  function scheduleRender(): void {
    if (rafPending) return;
    rafPending = window.requestAnimationFrame(() => {
      rafPending = 0;
      renderRows();
    });
  }

  function layout(): void {
    if (!opts) return;
    const tracks = opts.tracks;
    if (head) head.remove();
    head = buildHead(opts);
    host.insertBefore(head, scroll);

    if (tracks.length === 0) {
      spacer.style.height = "0px";
      spacer.replaceChildren();
      if (!emptyNode) {
        emptyNode = el("div", { class: "empty-state" }, [
          icon("music"),
          el("strong", { text: t("list.empty") }),
        ]);
      }
      if (!emptyNode.parentElement) scroll.parentElement?.insertBefore(emptyNode, scroll.nextSibling);
      return;
    }
    emptyNode?.remove();
    renderRows();
  }

  const onScroll = (): void => scheduleRender();
  scroll.addEventListener("scroll", onScroll, { passive: true });

  // Re-render rows when the playing track/state changes (active + EQ cells).
  let lastCurrent = app.get().player.current;
  let lastPlaying = app.get().player.isPlaying;
  const unsubscribe = app.subscribe((state) => {
    if (
      state.player.current !== lastCurrent ||
      state.player.isPlaying !== lastPlaying
    ) {
      lastCurrent = state.player.current;
      lastPlaying = state.player.isPlaying;
      if (opts) scheduleRender();
    }
  });

  return {
    el: host,
    update(next: TrackListOptions): void {
      opts = next;
      layout();
    },
    refresh(): void {
      if (opts) layout();
    },
    destroy(): void {
      unsubscribe();
      scroll.removeEventListener("scroll", onScroll);
      if (rafPending) window.cancelAnimationFrame(rafPending);
      host.remove();
    },
  };
}