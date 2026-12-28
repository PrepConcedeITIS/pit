// App entry: boot sequence, phase switching (boot → connect → main), the
// view router, global event subscriptions and keyboard shortcuts.

import "./styles.css";

import { api } from "./api";
import { events } from "./api";
import {
  app,
  currentRoute,
  loadPlaylists,
  refreshFavoriteIds,
  refreshLaterIds,
  refreshStatus,
  settleStatus,
  type AppStateData,
  type Route,
} from "./app-state";
import { onLocaleChange, setLocale, t } from "./i18n";
import { isEditableTarget } from "./lib/format";
import { installGlobalLogging } from "./logging";
import { BannerStack, type SystemBanner } from "./components/banner";
import { createConnectScreen } from "./components/connect";
import { offerUpdate } from "./components/update-offer";
import { el } from "./components/dom";
import { focusSearchInput, createTopbar, type TopbarHandle } from "./components/topbar";
import { createPlayerBar, type PlayerBarHandle } from "./components/player-bar";
import { createQueuePanel, type QueuePanelHandle } from "./components/queue-panel";
import { createSidebar, type SidebarHandle } from "./components/sidebar";
import { createAlbumView } from "./views/album";
import { createArtistView } from "./views/artist";
import { createFavoritesView } from "./views/favorites";
import { createHistoryView } from "./views/history";
import { createHomeView } from "./views/home";
import { createLaterView } from "./views/later";
import { createLibraryView } from "./views/library";
import { createMixView } from "./views/mix";
import { createPlaylistView } from "./views/playlist";
import { createRadioView } from "./views/radio";
import { createSearchView } from "./views/search";
import { createSettingsView } from "./views/settings";
import type { ViewHandle } from "./views/view";
import type { AppStatus } from "./types";

const root = document.getElementById("app") as HTMLElement;

let currentView: ViewHandle | null = null;
let systemBanner: SystemBanner = null;

// ---------------------------------------------------------------------------
// Boot
// ---------------------------------------------------------------------------

function startupScreen(): HTMLElement {
  const screen = el("div", { class: "connect-screen" });
  const card = el("div", { class: "connect-card" }, [
    el("div", { class: "row" }, [el("div", { class: "spinner" }), el("span", { text: t("boot.starting") })]),
  ]);
  screen.appendChild(card);
  return screen;
}

function applyLocaleFromSettings(status: AppStatus | null): void {
  const language = status?.settings?.language;
  if (language === "ru" || language === "en") setLocale(language);
}

async function boot(): Promise<void> {
  root.replaceChildren(startupScreen());

  // Locale comes from saved settings; register the reload-on-change listener
  // only afterwards so boot never reloads itself in a loop.
  const status = await settleStatus();
  applyLocaleFromSettings(status);
  // The native window title follows the UI language («Яма» / "The Pit").
  document.title = t("app.name");
  onLocaleChange(() => window.location.reload());

  registerEvents();

  if (status && status.connected && !status.needs_auth) {
    enterMain();
  } else {
    enterConnect(status);
  }
}

// ---------------------------------------------------------------------------
// Connect phase
// ---------------------------------------------------------------------------

function enterConnect(status: AppStatus | null): void {
  teardownMain();
  const screen = createConnectScreen({
    serverUrl: status?.server_url ?? status?.settings?.server_url ?? "",
    needsAuth: Boolean(status?.needs_auth),
    onConnected: () => enterMain(),
  });
  root.replaceChildren(screen);
  app.set({ phase: "connect", status });
}

// ---------------------------------------------------------------------------
// Main phase
// ---------------------------------------------------------------------------

interface MainShell {
  workspace: HTMLElement;
  viewHost: HTMLElement;
  sidebar: SidebarHandle;
  topbar: TopbarHandle;
  banners: BannerStack;
  queue: QueuePanelHandle;
  playerBar: PlayerBarHandle;
}

let shell: MainShell | null = null;

function enterMain(): void {
  const workspace = el("div", { class: "workspace" });
  const sidebar = createSidebar();
  const main = el("main", { class: "main" });
  const topbar = createTopbar();
  const banners = new BannerStack();
  const viewHost = el("div", { class: "view-host" });
  main.append(topbar.el, banners.el, viewHost);
  const queue = createQueuePanel();
  workspace.append(sidebar.el, main, queue.el);

  const playerBar = createPlayerBar();
  const appShell = el("div", { class: "app-shell" }, [workspace, playerBar.el]);
  root.replaceChildren(appShell);

  shell = { workspace, viewHost, sidebar, topbar, banners, queue, playerBar };
  app.set({ phase: "main" });

  renderShell(app.get());
  const unsubscribe = app.subscribe((state) => renderShell(state));
  shellUnsubscribe = unsubscribe;

  // Initial data + playback restore (Rust never auto-claims a session).
  void refreshStatus();
  void loadPlaylists();
  void refreshFavoriteIds();
  void refreshLaterIds();
  api.playerState().then((player) => app.set({ player })).catch(() => undefined);
  api.playerRestore();
  checkForStartupUpdate();

  mountRoute(currentRoute());
}

// ----- startup update check -----
//
// Silent by design: a failed check never nags; an available nightly is
// offered once per app run through a sticky toast with an install button.

let startupUpdateChecked = false;

function checkForStartupUpdate(): void {
  if (startupUpdateChecked) return;
  startupUpdateChecked = true;
  void api
    .checkForUpdates()
    .then((info) => {
      if (info.available) offerUpdate(info);
    })
    .catch(() => undefined);
}

let shellUnsubscribe: (() => void) | null = null;

function teardownMain(): void {
  shellUnsubscribe?.();
  shellUnsubscribe = null;
  currentView?.destroy();
  currentView = null;
  shell = null;
}

let lastRouteKey = "";

function renderShell(state: AppStateData): void {
  if (!shell) return;
  shell.sidebar.update({ route: state.route, playlists: state.playlists });
  shell.topbar.update({
    canGoBack: state.canGoBack,
    canGoForward: state.canGoForward,
    queueOpen: state.queueOpen,
    route: state.route,
  });
  shell.banners.setSystem(systemBanner);
  shell.banners.update({
    player: state.player,
    engineAvailable: state.player.engineAvailable,
    system: systemBanner,
  });
  shell.workspace.classList.toggle("queue-open", state.queueOpen);
  shell.queue.update(state.player);
  shell.playerBar.update(state.player);
  if (routeKey(state.route) !== lastRouteKey) {
    mountRoute(state.route);
  }
}

function routeKey(route: Route): string {
  return JSON.stringify(route);
}

function mountRoute(route: Route): void {
  lastRouteKey = routeKey(route);
  currentView?.destroy();
  currentView = buildView(route);
  shell?.viewHost.replaceChildren(currentView.el);
}

function buildView(route: Route): ViewHandle {
  switch (route.view) {
    case "home":
      return createHomeView();
    case "search":
      return createSearchView(route.query);
    case "radio":
      return createRadioView();
    case "library":
      return createLibraryView(route.tab);
    case "mix":
      return createMixView(route.kind);
    case "album":
      return createAlbumView(route.artist, route.album);
    case "artist":
      return createArtistView(route.artist);
    case "playlist":
      return createPlaylistView(route.id);
    case "favorites":
      return createFavoritesView();
    case "later":
      return createLaterView();
    case "history":
      return createHistoryView();
    case "settings":
      return createSettingsView({
        reconnect: (serverUrl) =>
          enterConnect({
            connected: false,
            server_url: serverUrl,
            needs_auth: false,
            settings: {} as AppStatus["settings"],
            about: {} as AppStatus["about"],
            engine_available: true,
            engine_name: "mpv",
          }),
      });
  }
}

// ---------------------------------------------------------------------------
// Rust → webview events
// ---------------------------------------------------------------------------

function registerEvents(): void {
  void events.onPlayerState((player) => {
    app.set({ player });
  });
  void events.onPosition((position) => {
    app.set({ position });
  });
  void events.onTrack((track) => {
    const state = app.get();
    if ((state.player.current?.id ?? null) === (track?.id ?? null) && state.player.current !== null) return;
    app.set({ player: { ...state.player, current: track } });
  });
  void events.onServerStatus((status) => {
    systemBanner = status.online ? null : "offline";
    if (status.online) {
      void refreshStatus();
      void loadPlaylists();
      void refreshFavoriteIds();
    }
    if (shell) {
      shell.banners.setSystem(systemBanner);
      shell.banners.update({
        player: app.get().player,
        engineAvailable: app.get().player.engineAvailable,
        system: systemBanner,
      });
    }
  });
  void events.onAuthRequired(() => {
    const status = app.get().status;
    systemBanner = "auth";
    if (app.get().phase === "main") {
      enterConnect(status);
    }
  });
}

// ---------------------------------------------------------------------------
// Keyboard shortcuts (global; ignored while typing)
// ---------------------------------------------------------------------------

window.addEventListener("keydown", (event) => {
  if (isEditableTarget(event.target)) return;
  if (app.get().phase !== "main") return;

  const seekStep = 5;
  switch (event.key) {
    case " ": {
      event.preventDefault();
      // Mirror the player bar: with no track loaded, play starts "for you".
      if (!app.get().player.current) {
        void api.radioStart({}).catch(() => undefined);
      } else {
        void api.playerToggle().catch(() => undefined);
      }
      break;
    }
    case "ArrowRight": {
      event.preventDefault();
      if (event.shiftKey) {
        void api.playerNext().catch(() => undefined);
      } else {
        const player = app.get().player;
        const target = Math.min(player.position + seekStep, player.duration || Number.MAX_SAFE_INTEGER);
        void api.playerSeek(target).catch(() => undefined);
      }
      break;
    }
    case "ArrowLeft": {
      event.preventDefault();
      if (event.shiftKey) {
        void api.playerPrevious().catch(() => undefined);
      } else {
        const player = app.get().player;
        void api.playerSeek(Math.max(0, player.position - seekStep)).catch(() => undefined);
      }
      break;
    }
    case "m":
    case "M": {
      void api.playerMute().catch(() => undefined);
      break;
    }
    case "/": {
      event.preventDefault();
      if (shell) focusSearchInput(shell.topbar.el);
      break;
    }
    default:
      break;
  }
});

installGlobalLogging();
boot();
