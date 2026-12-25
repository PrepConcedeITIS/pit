// Library: the catalog sections — tracks (static row list), artists and
// albums (card grids) — with per-tab search, server-side sorting and paging.
// The header (title, tabs, search/sort) is fixed; only the results area
// scrolls, and the wheel scrolls it from anywhere in the view (a wheel
// listener on the root forwards events that land on the fixed header).
// The view is created for one tab; switching tabs goes through the route so
// the sidebar highlights the active section.

import { playTracks, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { navigate } from "../app-state";
import { t, formatCount, type PluralKind } from "../i18n";
import { albumCard, artistCard, cardGrid, emptyState, loadingBlock } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { simpleTrackList, trackListHead } from "../components/track-list";
import { toast } from "../components/toast";
import {
  LIBRARY_DEFAULT_SORT,
  LIBRARY_PAGE_SIZE,
  LIBRARY_SORT_OPTIONS,
  LIBRARY_TABS,
  libraryRandomSeed,
  type LibraryTab,
} from "../lib/library";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { AlbumRow, ArtistRow, Track, TrackListOptions } from "../types";
import { page, type ViewHandle } from "./view";

const DEBOUNCE_MS = 300;

interface TabLabels {
  tab: string;
  search: string;
  empty: string;
  emptyHint?: string;
  plural: PluralKind;
  icon: "music" | "user" | "disc";
}

const TAB_LABELS: Record<LibraryTab, TabLabels> = {
  tracks: {
    tab: "library.tracks",
    search: "library.searchTracks",
    empty: "library.emptyTracks",
    emptyHint: "library.emptyTracksHint",
    plural: "tracks",
    icon: "music",
  },
  artists: {
    tab: "library.artists",
    search: "library.searchArtists",
    empty: "library.emptyArtists",
    plural: "artists",
    icon: "user",
  },
  albums: {
    tab: "library.albums",
    search: "library.searchAlbums",
    empty: "library.emptyAlbums",
    plural: "albums",
    icon: "disc",
  },
};

interface RememberedTab {
  sort: string;
  query: string;
}

// Per-tab sort/query memory survives tab switches (the view remounts when
// the route's tab changes).
const remembered: Record<LibraryTab, RememberedTab> = {
  tracks: { sort: LIBRARY_DEFAULT_SORT.tracks, query: "" },
  artists: { sort: LIBRARY_DEFAULT_SORT.artists, query: "" },
  albums: { sort: LIBRARY_DEFAULT_SORT.albums, query: "" },
};

// Seed of the current "shuffle" session; a new one is drawn each time the
// user picks the random sort so pages stay stable within the session.
let randomSeed = 0;

type PageItem = Track | ArtistRow | AlbumRow;

interface PageResult {
  items: PageItem[];
  total: number;
}

function normalizedTotal(value: unknown, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value) && value >= fallback ? value : fallback;
}

export function createLibraryView(tab: LibraryTab): ViewHandle {
  const parts = page();
  const labels = TAB_LABELS[tab];
  const memory = remembered[tab];
  // Scroll memory key: per tab, so switching tabs and coming back restores
  // the list offset (the sort/query memory above works the same way).
  const scrollKey = `library:${tab}`;
  let scrollRecallPending = true;

  let disposed = false;
  let generation = 0;
  let loading = false;
  let loadingMore = false;
  let loadError: unknown = null;
  let total = 0;

  let tracks: Track[] = [];
  let rows: (ArtistRow | AlbumRow)[] = [];

  let listHost: HTMLElement | null = null;
  let listFooter: HTMLElement | null = null;
  let listMore: HTMLButtonElement | null = null;

  let gridHost: HTMLElement | null = null;
  let gridFooter: HTMLElement | null = null;
  let gridMore: HTMLButtonElement | null = null;

  // ----- header + toolbar -----

  const countEl = el("div", { class: "page-subtitle", text: "" });
  const header = el("div", { class: "view-header-row" }, [
    el("div", { class: "header-meta" }, [
      el("div", { class: "eyebrow", text: t("nav.library") }),
      el("h1", { class: "page-title", text: t("library.title") }),
      countEl,
    ]),
  ]);

  const seg = el("div", { class: "seg", role: "tablist", "aria-label": t("library.sections") });
  for (const key of LIBRARY_TABS) {
    const button = el("button", {
      class: key === tab ? "seg-btn active" : "seg-btn",
      type: "button",
      role: "tab",
      "aria-selected": key === tab ? "true" : "false",
      text: t(TAB_LABELS[key].tab),
    });
    button.addEventListener("click", () => {
      if (key === tab) return;
      navigate({ view: "library", tab: key });
    });
    seg.appendChild(button);
  }

  const input = el("input", {
    type: "search",
    placeholder: t(labels.search),
    "aria-label": t("common.search"),
    value: memory.query,
    autocomplete: "off",
  });
  const searchBox = el("div", { class: "search-box library-search" }, [icon("search"), input]);

  const sortSelect = el("select", {
    class: "select library-sort",
    "aria-label": t("library.sortLabel"),
  });
  for (const option of LIBRARY_SORT_OPTIONS[tab]) {
    sortSelect.appendChild(el("option", { value: option.value, text: t(option.labelKey) }));
  }
  const allowedSorts = new Set(LIBRARY_SORT_OPTIONS[tab].map((option) => option.value));
  if (!allowedSorts.has(memory.sort)) memory.sort = LIBRARY_DEFAULT_SORT[tab];
  sortSelect.value = memory.sort;

  const toolbar = el("div", { class: "library-controls" }, [seg, searchBox, sortSelect]);
  const top = el("div", { class: "library-top" }, [header, toolbar]);
  // Fixed header (everything before the results) + scrollable results below.
  parts.root.insertBefore(top, parts.scroll);
  const results = parts.scroll;
  results.classList.add("library-results");

  // The wheel must scroll the results no matter where the pointer is —
  // including over the fixed header / tabs / toolbar.
  const onWheel = (event: WheelEvent) => {
    if (event.ctrlKey || results.contains(event.target as Node)) return;
    const delta = event.deltaMode === 1 ? event.deltaY * 40 : event.deltaY;
    if (delta === 0) return;
    results.scrollTop += delta;
    event.preventDefault();
  };
  parts.root.addEventListener("wheel", onWheel, { passive: false });

  function syncRandomState(): void {
    const random = sortSelect.value === "random";
    input.disabled = random;
    if (random) {
      input.value = "";
      memory.query = "";
    }
  }
  syncRandomState();

  // ----- shared helpers -----

  function shownCount(): number {
    return tab === "tracks" ? tracks.length : rows.length;
  }

  function updateCount(): void {
    const shown = shownCount();
    if (total <= 0) {
      countEl.textContent = "";
      return;
    }
    countEl.textContent =
      shown >= total ? formatCount(total, labels.plural) : t("library.shownOf", { shown, total });
  }

  function emptyBlock(): HTMLElement {
    const query = input.value.trim();
    if (query) {
      return emptyState(t("library.emptySearch"), t("library.emptySearchHint"), "search");
    }
    return emptyState(t(labels.empty), labels.emptyHint ? t(labels.emptyHint) : undefined, labels.icon);
  }

  function errorBlock(err: unknown): HTMLElement {
    const box = emptyState(t("common.failed"), errorMessage(err), "alert");
    const retry = el("button", { class: "btn small", type: "button", text: t("common.retry") });
    retry.addEventListener("click", () => void loadReset());
    box.appendChild(retry);
    return box;
  }

  function syncMoreButton(button: HTMLButtonElement, footer: HTMLElement): void {
    const shown = shownCount();
    footer.classList.toggle("hidden", !(shown > 0 && shown < total));
    button.disabled = loadingMore;
    button.textContent = loadingMore ? t("list.loadingMore") : t("library.showMore");
  }

  async function fetchPage(offset: number): Promise<PageResult> {
    const q = input.value.trim();
    const sort = sortSelect.value;
    const seed = sort === "random" ? randomSeed : undefined;
    if (tab === "tracks") {
      const reply = await api.library({ q, sort, seed, offset, limit: LIBRARY_PAGE_SIZE });
      const items = reply.tracks ?? [];
      return { items, total: normalizedTotal(reply.total, items.length) };
    }
    if (tab === "artists") {
      const reply = await api.artists({ q, sort, seed, offset, limit: LIBRARY_PAGE_SIZE });
      const items = reply.artists ?? [];
      return { items, total: normalizedTotal(reply.total, items.length) };
    }
    const reply = await api.albums({ q, sort, seed, offset, limit: LIBRARY_PAGE_SIZE });
    const items = reply.albums ?? [];
    return { items, total: normalizedTotal(reply.total, items.length) };
  }

  // ----- tracks tab -----

  function trackOptions(): TrackListOptions {
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    return {
      tracks,
      onPlay: (index) => void playTracks(ids, index),
      onToggleLike: (track) => void toggleFavoriteTrack(track),
      contextTrack: (track) => trackMenuItems(track),
    };
  }

  function renderTracks(): void {
    if (!listHost || !listFooter || !listMore) return;
    if (loading && tracks.length === 0) {
      listHost.replaceChildren(loadingBlock());
      listFooter.classList.add("hidden");
      updateCount();
      return;
    }
    if (loadError && tracks.length === 0) {
      listHost.replaceChildren(errorBlock(loadError));
      listFooter.classList.add("hidden");
      updateCount();
      return;
    }
    if (tracks.length === 0) {
      listHost.replaceChildren(emptyBlock());
      listFooter.classList.add("hidden");
      updateCount();
      return;
    }
    const opts = trackOptions();
    const listEl = simpleTrackList(tracks, opts);
    listEl.prepend(trackListHead(opts));
    listHost.replaceChildren(listEl);
    syncMoreButton(listMore, listFooter);
    updateCount();
  }

  // ----- artists / albums tabs -----

  function gridCard(row: ArtistRow | AlbumRow): HTMLElement {
    if (tab === "artists") {
      const artist = row as ArtistRow;
      return artistCard(artist, {
        onClick: () => navigate({ view: "artist", artist: artist.artist }),
      });
    }
    const album = row as AlbumRow;
    return albumCard(album, {
      onClick: () => navigate({ view: "album", artist: album.artist, album: album.album }),
      onPlay: () =>
        void api.playAlbum(album.artist, album.album).catch((err) => toast(errorMessage(err), { error: true })),
    });
  }

  function renderGrid(): void {
    if (!gridHost || !gridFooter || !gridMore) return;
    if (loading && rows.length === 0) {
      gridHost.replaceChildren(loadingBlock());
      gridFooter.classList.add("hidden");
      updateCount();
      return;
    }
    if (loadError && rows.length === 0) {
      gridHost.replaceChildren(errorBlock(loadError));
      gridFooter.classList.add("hidden");
      updateCount();
      return;
    }
    if (rows.length === 0) {
      gridHost.replaceChildren(emptyBlock());
      gridFooter.classList.add("hidden");
      updateCount();
      return;
    }
    gridHost.replaceChildren(cardGrid(rows.map(gridCard)));
    syncMoreButton(gridMore, gridFooter);
    updateCount();
  }

  function render(): void {
    if (tab === "tracks") renderTracks();
    else renderGrid();
  }

  // ----- loading -----

  async function loadReset(): Promise<void> {
    if (disposed) return;
    const gen = ++generation;
    loading = true;
    loadingMore = false;
    loadError = null;
    total = 0;
    if (tab === "tracks") tracks = [];
    else rows = [];
    results.scrollTop = 0;
    render();
    try {
      const pageResult = await fetchPage(0);
      if (disposed || gen !== generation) return;
      loading = false;
      total = Math.max(pageResult.total, pageResult.items.length);
      if (tab === "tracks") tracks = pageResult.items as Track[];
      else rows = pageResult.items as (ArtistRow | AlbumRow)[];
      render();
    } catch (err) {
      if (disposed || gen !== generation) return;
      loading = false;
      loadError = err;
      render();
    }
    if (scrollRecallPending) {
      scrollRecallPending = false;
      recallScroll(scrollKey, results);
    }
  }

  async function loadMore(): Promise<void> {
    if (disposed || loading || loadingMore) return;
    const shown = shownCount();
    if (shown <= 0 || shown >= total) return;
    const gen = generation;
    loadingMore = true;
    if (tab === "tracks") {
      if (listMore && listFooter) syncMoreButton(listMore, listFooter);
    } else if (gridMore && gridFooter) {
      syncMoreButton(gridMore, gridFooter);
    }
    try {
      const pageResult = await fetchPage(shown);
      if (disposed || gen !== generation) return;
      loadingMore = false;
      const next = pageResult.items;
      if (next.length === 0) {
        total = shown;
      } else {
        total = Math.max(pageResult.total, shown + next.length);
        if (tab === "tracks") tracks = [...tracks, ...(next as Track[])];
        else rows = [...rows, ...(next as (ArtistRow | AlbumRow)[])];
      }
      render();
    } catch (err) {
      if (disposed || gen !== generation) return;
      loadingMore = false;
      toast(errorMessage(err), { error: true });
      if (tab === "tracks") {
        if (listMore && listFooter) syncMoreButton(listMore, listFooter);
      } else if (gridMore && gridFooter) {
        syncMoreButton(gridMore, gridFooter);
      }
    }
  }

  // ----- content host per tab (all inside the single page scroller) -----

  if (tab === "tracks") {
    listHost = el("div", { class: "library-list" });
    listMore = el("button", { class: "btn", type: "button", text: t("library.showMore") });
    listMore.addEventListener("click", () => void loadMore());
    listFooter = el("div", { class: "library-more-row" }, [listMore]);
    parts.scroll.append(listHost, listFooter);
  } else {
    gridHost = el("div", {});
    gridMore = el("button", { class: "btn", type: "button", text: t("library.showMore") });
    gridMore.addEventListener("click", () => void loadMore());
    gridFooter = el("div", { class: "library-more-row" }, [gridMore]);
    parts.scroll.append(gridHost, gridFooter);
  }

  // ----- events -----

  let debounce = 0;
  input.addEventListener("input", () => {
    memory.query = input.value;
    window.clearTimeout(debounce);
    debounce = window.setTimeout(() => void loadReset(), DEBOUNCE_MS);
  });

  sortSelect.addEventListener("change", () => {
    memory.sort = sortSelect.value;
    if (sortSelect.value === "random") {
      randomSeed = libraryRandomSeed();
    }
    syncRandomState();
    void loadReset();
  });

  void loadReset();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      window.clearTimeout(debounce);
      rememberScroll(scrollKey, results);
      parts.root.removeEventListener("wheel", onWheel);
    },
  };
}
