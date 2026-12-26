// Shelf building blocks: section headers and the clickable cards used on
// Home / Search / Artist / Favorites (albums, artists, playlists, mixes).

import { t, formatCount } from "../i18n";
import type { AlbumRow, ArtistRow, Mix, Playlist } from "../types";
import { artworkImg, artworkPathForCoverId } from "./artwork";
import { el, type ChildNodeLike } from "./dom";
import { icon, type IconName } from "./icons";

export interface SectionOptions {
  /** Right-aligned action element (e.g. a "show all" button). */
  action?: HTMLElement;
  sub?: string;
  titleKey?: string;
}

export function section(title: string, opts?: SectionOptions): HTMLElement {
  const head = el("div", { class: "section-head" }, [el("h2", { class: "section-title", text: title })]);
  if (opts?.action) head.appendChild(opts.action);
  const sectionEl = el("section", { class: "section" });
  sectionEl.appendChild(head);
  if (opts?.sub) sectionEl.appendChild(el("p", { class: "section-sub", text: opts.sub }));
  return sectionEl;
}

export function cardGrid(children: ChildNodeLike[], compact?: boolean): HTMLElement {
  return el("div", { class: compact ? "card-grid compact" : "card-grid" }, children);
}

/**
 * Horizontal card strip (weekday mixes): cards keep a fixed width and the
 * row scrolls horizontally only when they do not fit the viewport.
 */
export function cardRow(children: ChildNodeLike[]): HTMLElement {
  return el("div", { class: "card-row" }, children);
}

function cardPlayButton(onPlay: () => void): HTMLElement {
  const button = el("button", {
    class: "card-play",
    type: "button",
    "aria-label": t("common.play"),
  });
  button.appendChild(icon("play"));
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    onPlay();
  });
  return button;
}

export interface CardOptions {
  onClick: () => void;
  onPlay?: () => void;
  subtitle?: string;
  badge?: string;
  round?: boolean;
  muted?: boolean;
  highlight?: boolean;
  icon?: IconName;
}

function baseCard(opts: CardOptions): HTMLElement {
  const classes = ["card"];
  if (opts.muted) classes.push("muted");
  if (opts.highlight) classes.push("highlight");
  const card = el("button", { class: classes.join(" "), type: "button" });
  card.addEventListener("click", opts.onClick);
  return card;
}

export function albumCard(album: AlbumRow, opts: CardOptions & { onPlay?: () => void }): HTMLElement {
  const card = baseCard(opts);
  card.appendChild(
    artworkImg({
      path: album.artwork ?? artworkPathForCoverId(album.cover_track_id),
      className: "card-art",
      icon: "disc",
    }),
  );
  if (opts.onPlay) card.appendChild(cardPlayButton(opts.onPlay));
  card.appendChild(el("div", { class: "card-title", text: album.album }));
  card.appendChild(
    el("div", {
      class: "card-subtitle",
      text: opts.subtitle ?? album.artist,
    }),
  );
  if (opts.badge) card.appendChild(el("span", { class: "card-badge", text: opts.badge }));
  return card;
}

export function artistCard(artist: ArtistRow, opts: CardOptions): HTMLElement {
  const card = baseCard({ ...opts, round: true });
  card.appendChild(
    artworkImg({
      path: artist.artwork ?? artworkPathForCoverId(artist.cover_track_id),
      className: "card-art round",
      icon: "user",
    }),
  );
  card.appendChild(el("div", { class: "card-title", text: artist.artist }));
  const tracks = artist.tracks ?? 0;
  card.appendChild(
    el("div", {
      class: "card-subtitle",
      text: opts.subtitle ?? (tracks > 0 ? formatCount(tracks, "tracks") : ""),
    }),
  );
  return card;
}

export function playlistCard(playlist: Playlist, opts: CardOptions & { onPlay?: () => void }): HTMLElement {
  const card = baseCard(opts);
  card.appendChild(
    artworkImg({
      path: playlist.cover_artwork ?? artworkPathForCoverId(playlist.cover_track_id),
      className: "card-art",
      icon: "list",
    }),
  );
  if (opts.onPlay) card.appendChild(cardPlayButton(opts.onPlay));
  card.appendChild(el("div", { class: "card-title", text: playlist.name }));
  const count = playlist.track_count ?? 0;
  card.appendChild(
    el("div", {
      class: "card-subtitle",
      text: opts.subtitle ?? (count > 0 ? formatCount(count, "tracks") : ""),
    }),
  );
  return card;
}

export function mixCard(mix: Mix, opts: CardOptions & { onPlay?: () => void }): HTMLElement {
  const card = baseCard({
    ...opts,
    muted: mix.ready === false && !opts.muted ? true : opts.muted,
    highlight: mix.highlight,
  });
  card.appendChild(
    artworkImg({
      path: artworkPathForCoverId(mix.cover_track_id),
      className: "card-art",
      icon: "music",
    }),
  );
  if (opts.onPlay && mix.ready !== false) card.appendChild(cardPlayButton(opts.onPlay));
  card.appendChild(el("div", { class: "card-title", text: mix.title || mix.name || mix.kind }));
  let subtitle = opts.subtitle ?? "";
  if (!subtitle) {
    if (mix.ready === false) subtitle = t("home.mixPending");
    else if ((mix.tracks ?? 0) > 0) subtitle = formatCount(mix.tracks ?? 0, "tracks");
  }
  card.appendChild(el("div", { class: "card-subtitle", text: subtitle }));
  const badge = opts.badge ?? (mix.today ? t("home.mixToday") : mix.stale ? t("home.mixStale") : "");
  if (badge) card.appendChild(el("span", { class: "card-badge", text: badge }));
  return card;
}

export function emptyState(text: string, hint?: string, iconName: IconName = "music"): HTMLElement {
  return el("div", { class: "empty-state" }, [
    icon(iconName),
    el("strong", { text }),
    hint ? el("span", { text: hint }) : null,
  ]);
}

export function loadingBlock(): HTMLElement {
  return el("div", { class: "loading-block" }, [
    el("div", { class: "spinner" }),
    el("span", { text: t("common.loading") }),
  ]);
}