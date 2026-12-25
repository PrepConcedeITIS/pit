// Search: debounced queries over tracks, artists and albums.

import { playTracks, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { navigate } from "../app-state";
import { t } from "../i18n";
import { albumCard, artistCard, cardGrid, emptyState, section } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { simpleTrackList } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { AlbumRow, ArtistRow, Track } from "../types";
import { page, type ViewHandle } from "./view";

const PAGE_SIZE = 20;
const DEBOUNCE_MS = 300;

export function createSearchView(initialQuery: string): ViewHandle {
  const parts = page();
  // Scroll memory key: the route's initial query (the in-view input is local
  // state and does not change the route).
  const scrollKey = `search:${initialQuery}`;
  let scrollRecallPending = true;

  const input = el("input", {
    type: "text",
    placeholder: t("search.placeholder"),
    "aria-label": t("common.search"),
    value: initialQuery,
  });
  const searchIcon = icon("search");
  const box = el("div", { class: "search-box", style: "width:100%;max-width:560px;height:44px" }, [
    searchIcon,
    input,
  ]);
  const results = el("div", {});
  const header = el("div", { class: "view-header-row", style: "align-items:center" }, [
    el("div", { class: "header-meta grow" }, [
      el("h1", { class: "page-title", style: "font-size:28px", text: t("search.title") }),
      box,
    ]),
  ]);
  parts.scroll.append(header, results);

  let disposed = false;
  let debounceTimer = 0;
  let generation = 0;

  function renderEmpty(query: string): void {
    results.replaceChildren(
      emptyState(
        query ? t("search.empty", { query }) : t("search.typeToSearch"),
        query ? t("search.emptyHint") : undefined,
        "search",
      ),
    );
  }

  async function run(query: string): Promise<void> {
    const gen = ++generation;
    const first = scrollRecallPending;
    if (!query) {
      renderEmpty("");
      return;
    }
    results.replaceChildren(el("p", { class: "muted", text: t("search.searching") }));
    try {
      const [tracksReply, artistsReply, albumsReply] = await Promise.all([
        api.library({ q: query, limit: PAGE_SIZE }),
        api.artists({ q: query, limit: 8 }),
        api.albums({ q: query, limit: 12 }),
      ]);
      if (disposed || gen !== generation) return;
      renderResults(query, tracksReply.tracks ?? [], artistsReply.artists ?? [], albumsReply.albums ?? []);
    } catch (err) {
      if (disposed || gen !== generation) return;
      results.replaceChildren(emptyState(t("common.failed"), errorMessage(err), "alert"));
    }
    if (first && gen === generation) {
      scrollRecallPending = false;
      recallScroll(scrollKey, parts.scroll);
    }
  }

  function renderResults(query: string, tracks: Track[], artists: ArtistRow[], albums: AlbumRow[]): void {
    results.replaceChildren();
    if (tracks.length === 0 && artists.length === 0 && albums.length === 0) {
      renderEmpty(query);
      return;
    }

    if (artists.length > 0) {
      const sectionEl = section(t("search.artists"));
      sectionEl.appendChild(
        cardGrid(
          artists.map((artist) =>
            artistCard(artist, {
              onClick: () => navigate({ view: "artist", artist: artist.artist }),
            }),
          ),
        ),
      );
      results.appendChild(sectionEl);
    }

    if (albums.length > 0) {
      const sectionEl = section(t("search.albums"));
      sectionEl.appendChild(
        cardGrid(
          albums.map((album) =>
            albumCard(album, {
              onClick: () => navigate({ view: "album", artist: album.artist, album: album.album }),
              onPlay: () => void api.playAlbum(album.artist, album.album).catch((err) => toast(errorMessage(err), { error: true })),
            }),
          ),
        ),
      );
      results.appendChild(sectionEl);
    }

    if (tracks.length > 0) {
      const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
      const sectionEl = section(t("search.tracks"));
      sectionEl.appendChild(
        simpleTrackList(tracks, {
          tracks,
          compact: true,
          onPlay: (index) => void playTracks(ids, index),
          onToggleLike: (track) => void toggleFavoriteTrack(track),
          contextTrack: (track) => trackMenuItems(track),
        }),
      );
      results.appendChild(sectionEl);
    }
  }

  input.addEventListener("input", () => {
    window.clearTimeout(debounceTimer);
    debounceTimer = window.setTimeout(() => void run(input.value.trim()), DEBOUNCE_MS);
  });

  if (initialQuery) void run(initialQuery);
  else renderEmpty("");
  window.setTimeout(() => input.focus(), 0);

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      window.clearTimeout(debounceTimer);
      rememberScroll(scrollKey, parts.scroll);
    },
  };
}
