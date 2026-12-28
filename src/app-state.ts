// Central app state: one pub/sub store shared by every component, plus the
// view-route model with back/forward history (the app has no URL router —
// see PLAN.md §6 and the web UI's setView() approach).

import { createStore, type Store } from "./lib/store";
import { api } from "./api";
import type { LibraryTab } from "./lib/library";
import type {
  AppStatus,
  PlayerState,
  Playlist,
  PositionEvent,
} from "./types";

export type Route =
  | { view: "home" }
  | { view: "search"; query: string }
  | { view: "radio" }
  | { view: "library"; tab: LibraryTab }
  | { view: "mix"; kind: string }
  | { view: "album"; artist: string; album: string }
  | { view: "artist"; artist: string }
  | { view: "playlist"; id: number }
  | { view: "favorites" }
  | { view: "later" }
  | { view: "history" }
  | { view: "settings" };

export type Phase = "boot" | "connect" | "main";

export interface AppStateData {
  phase: Phase;
  status: AppStatus | null;
  serverOnline: boolean;
  player: PlayerState;
  position: PositionEvent;
  route: Route;
  canGoBack: boolean;
  canGoForward: boolean;
  queueOpen: boolean;
  playlists: Playlist[];
  /** Favorited track ids; `null` until the first favorites load. */
  favoriteTrackIds: number[] | null;
  /** Track ids in Listen Later; `null` until the first later load. */
  laterTrackIds: number[] | null;
}

export const emptyPlayer: PlayerState = {
  current: null,
  queue: [],
  tracks: null,
  sessionId: null,
  mode: "",
  fixed: false,
  ended: false,
  isPlaying: false,
  busy: false,
  position: 0,
  duration: 0,
  volume: 0.8,
  muted: false,
  anchor: null,
  stationName: null,
  rating: null,
  error: null,
  maturity: null,
  owned: true,
  engineAvailable: true,
};

export const app: Store<AppStateData> = createStore<AppStateData>({
  phase: "boot",
  status: null,
  serverOnline: true,
  player: emptyPlayer,
  position: { position: 0, duration: 0, playing: false },
  route: { view: "home" },
  canGoBack: false,
  canGoForward: false,
  queueOpen: false,
  playlists: [],
  favoriteTrackIds: null,
  laterTrackIds: null,
});

// ----- navigation history -----
//
// The route stack is mirrored into the browser History API so native
// back/forward triggers work: mouse side buttons (XButton1/2), Alt+←/→ and
// any webview chrome navigate the real history, popstate maps the entry back
// onto the stack. Entries are never trimmed, so the index stored in each
// history entry always stays valid.

const hasWindow = typeof window !== "undefined";
let history: Route[] = [{ view: "home" }];
let historyIndex = 0;

function sameRoute(a: Route, b: Route): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function publishHistory(): void {
  app.set({
    route: history[historyIndex],
    canGoBack: historyIndex > 0,
    canGoForward: historyIndex < history.length - 1,
  });
}

function browserSync(mode: "push" | "replace"): void {
  if (!hasWindow) return;
  try {
    const state = { musikIdx: historyIndex };
    if (mode === "replace") window.history.replaceState(state, "");
    else window.history.pushState(state, "");
  } catch {
    // History API unavailable in this embedding; the in-app buttons still
    // work, only the native triggers are lost.
  }
}

if (hasWindow) {
  try {
    window.history.replaceState({ musikIdx: 0 }, "");
  } catch {
    // ignore — browserSync degrades gracefully
  }
  window.addEventListener("popstate", (event) => {
    const idx = (event.state as { musikIdx?: unknown } | null)?.musikIdx;
    if (typeof idx !== "number" || idx < 0 || idx >= history.length) return;
    historyIndex = idx;
    publishHistory();
  });
}

export function navigate(route: Route, opts?: { replace?: boolean }): void {
  if (opts?.replace && historyIndex >= 0 && sameRoute(history[historyIndex], route)) {
    // Still refresh so callers can rely on a store event per navigate().
    history[historyIndex] = route;
    publishHistory();
    return;
  }
  if (opts?.replace && historyIndex >= 0) {
    history[historyIndex] = route;
    browserSync("replace");
  } else {
    history = [...history.slice(0, historyIndex + 1), route];
    historyIndex = history.length - 1;
    browserSync("push");
  }
  publishHistory();
}

export function goBack(): void {
  if (historyIndex <= 0) return;
  // Prefer the real history so popstate keeps the stack in sync; the manual
  // fallback covers environments without a working History API.
  if (hasWindow) {
    try {
      window.history.go(-1);
      return;
    } catch {
      // fall through to the manual move
    }
  }
  historyIndex -= 1;
  publishHistory();
}

export function goForward(): void {
  if (historyIndex >= history.length - 1) return;
  if (hasWindow) {
    try {
      window.history.go(1);
      return;
    } catch {
      // fall through to the manual move
    }
  }
  historyIndex += 1;
  publishHistory();
}

export function currentRoute(): Route {
  return history[historyIndex];
}

export function setQueueOpen(open: boolean): void {
  app.set({ queueOpen: open });
}

export function toggleQueue(): void {
  app.set({ queueOpen: !app.get().queueOpen });
}

// ----- status / catalog refreshers (shared by several views) -----

export async function refreshStatus(): Promise<AppStatus | null> {
  try {
    const status = await api.status();
    app.set({ status, phase: status.connected && !status.needs_auth ? "main" : "connect" });
    return status;
  } catch {
    return null;
  }
}

export async function loadPlaylists(): Promise<void> {
  try {
    const reply = await api.playlistsList();
    app.set({ playlists: reply.playlists ?? [] });
  } catch {
    // Sidebar keeps the previous list; the views surface real errors.
  }
}

export async function refreshFavoriteIds(): Promise<void> {
  try {
    const reply = await api.favoritesList();
    app.set({ favoriteTrackIds: reply.ids ?? [] });
  } catch {
    // Hearts simply stay unliked until the next successful load.
  }
}

export async function refreshLaterIds(): Promise<void> {
  try {
    const reply = await api.laterList();
    app.set({
      laterTrackIds: (reply.tracks ?? []).map((entry) => entry.track_id),
    });
  } catch {
    // Later toggles stay optimistic until the next successful load.
  }
}

/**
 * Poll `app_status` while the Rust startup task is still authenticating:
 * before it finishes, `connected`/`needs_auth` are both false. Resolves with
 * the first settled status, or null after ~30 s.
 */
export async function settleStatus(): Promise<AppStatus | null> {
  for (let attempt = 0; attempt < 30; attempt += 1) {
    const status = await refreshStatus();
    if (status && (status.connected || status.needs_auth)) return status;
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  return refreshStatus();
}