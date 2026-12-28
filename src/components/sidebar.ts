// Left sidebar: brand, main navigation, library shortcuts (favorites,
// listen later), the playlist list, and the settings footer.

import { navigate, type Route } from "../app-state";
import { createPlaylistDialog } from "../actions";
import { t } from "../i18n";
import type { Playlist } from "../types";
import logoUrl from "../assets/logo.png";
import { el } from "./dom";
import { artworkImg } from "./artwork";
import { icon, type IconName } from "./icons";

interface NavEntry {
  icon: IconName;
  labelKey: string;
  route: Route;
  matches: (route: Route) => boolean;
}

function routeKey(route: Route): string {
  return JSON.stringify(route);
}

const NAV_ENTRIES: NavEntry[] = [
  { icon: "home", labelKey: "nav.home", route: { view: "home" }, matches: (r) => r.view === "home" },
  { icon: "search", labelKey: "nav.search", route: { view: "search", query: "" }, matches: (r) => r.view === "search" },
  { icon: "radio", labelKey: "nav.radio", route: { view: "radio" }, matches: (r) => r.view === "radio" },
  {
    icon: "music",
    labelKey: "nav.tracks",
    route: { view: "library", tab: "tracks" },
    matches: (r) => r.view === "library" && r.tab === "tracks",
  },
  {
    icon: "user",
    labelKey: "nav.artists",
    route: { view: "library", tab: "artists" },
    matches: (r) => r.view === "library" && r.tab === "artists",
  },
  {
    icon: "disc",
    labelKey: "nav.albums",
    route: { view: "library", tab: "albums" },
    matches: (r) => r.view === "library" && r.tab === "albums",
  },
];

export interface SidebarHandle {
  el: HTMLElement;
  update(state: { route: Route; playlists: Playlist[] }): void;
}

export function createSidebar(): SidebarHandle {
  const sidebar = el("aside", { class: "sidebar" });

  // Brand
  const brandMark = el("div", { class: "brand-mark" });
  brandMark.appendChild(el("img", { class: "brand-logo", src: logoUrl, alt: "", draggable: "false" }));
  sidebar.appendChild(el("div", { class: "brand" }, [brandMark, el("div", { class: "brand-name", text: t("app.name") })]));

  // Main nav
  const navList = el("nav", { class: "nav-list" });
  const navButtons = new Map<string, HTMLButtonElement>();
  for (const entry of NAV_ENTRIES) {
    const button = el("button", { class: "nav-item", type: "button" });
    button.appendChild(icon(entry.icon));
    button.appendChild(el("span", { text: t(entry.labelKey) }));
    button.addEventListener("click", () => navigate(entry.route));
    navList.appendChild(button);
    navButtons.set(routeKey(entry.route), button);
  }
  sidebar.appendChild(navList);

  // Library section: heading + playlist list
  const newButton = el("button", { class: "icon-btn", type: "button", "aria-label": t("nav.newPlaylist"), title: t("nav.newPlaylist") });
  newButton.appendChild(icon("plus"));
  newButton.addEventListener("click", () => createPlaylistDialog());

  const heading = el("div", { class: "sidebar-heading" }, [el("span", { text: t("nav.library") }), newButton]);
  const scroll = el("div", { class: "sidebar-scroll" });
  const section = el("div", { class: "sidebar-section" }, [heading, scroll]);
  sidebar.appendChild(section);

  // Fixed library shortcuts
  function shortcutLink(iconName: IconName, thumbClass: string, labelKey: string, route: Route, view: string): HTMLElement {
    const link = el("button", { class: "playlist-link", type: "button", "data-id": view });
    const thumb = el("div", { class: `playlist-thumb ${thumbClass}` });
    thumb.appendChild(icon(iconName));
    link.appendChild(thumb);
    link.appendChild(
      el("span", { class: "playlist-link-text" }, [el("span", { class: "playlist-link-name", text: t(labelKey) })]),
    );
    link.addEventListener("click", () => navigate(route));
    return link;
  }
  const favoritesLink = shortcutLink("heart", "heart", "nav.favorites", { view: "favorites" }, "favorites");
  const laterLink = shortcutLink("clock", "later", "nav.later", { view: "later" }, "later");
  const historyLink = shortcutLink("history", "history", "nav.history", { view: "history" }, "history");
  scroll.appendChild(favoritesLink);
  scroll.appendChild(laterLink);
  scroll.appendChild(historyLink);

  // Playlist rows are re-rendered when the list or the active row changes.
  const playlistHost = el("div", {});
  scroll.appendChild(playlistHost);
  let lastSignature = "";

  function renderPlaylists(playlists: Playlist[], activeId: number | null): void {
    const fragment = document.createDocumentFragment();
    for (const playlist of playlists) {
      const link = el("button", {
        class: playlist.id === activeId ? "playlist-link active" : "playlist-link",
        type: "button",
        "data-id": String(playlist.id),
      });
      const path = playlist.cover_artwork ?? (playlist.cover_track_id ? `/api/artwork/${playlist.cover_track_id}` : null);
      const thumb = artworkImg({ path, className: "playlist-thumb", icon: "list" });
      link.appendChild(thumb);
      const count = playlist.track_count ?? 0;
      link.appendChild(
        el("span", { class: "playlist-link-text" }, [
          el("span", { class: "playlist-link-name", text: playlist.name }),
          count > 0 ? el("span", { class: "playlist-link-meta", text: String(count) }) : null,
        ]),
      );
      link.addEventListener("click", () => navigate({ view: "playlist", id: playlist.id }));
      fragment.appendChild(link);
    }
    playlistHost.replaceChildren(fragment);
  }

  // Footer: settings
  const footer = el("div", { class: "sidebar-footer" });
  const settingsButton = el("button", { class: "nav-item", type: "button" });
  settingsButton.appendChild(icon("sliders"));
  settingsButton.appendChild(el("span", { text: t("nav.settings") }));
  settingsButton.addEventListener("click", () => navigate({ view: "settings" }));
  footer.appendChild(settingsButton);
  sidebar.appendChild(footer);

  return {
    el: sidebar,
    update(state) {
      const view = state.route.view;
      for (const entry of NAV_ENTRIES) {
        const button = navButtons.get(routeKey(entry.route));
        if (button) button.classList.toggle("active", entry.matches(state.route));
      }
      favoritesLink.classList.toggle("active", view === "favorites");
      laterLink.classList.toggle("active", view === "later");
      historyLink.classList.toggle("active", view === "history");
      settingsButton.classList.toggle("active", view === "settings");

      const activeId = view === "playlist" ? state.route.id : null;
      const signature = `${activeId}:${state.playlists.map((p) => `${p.id}:${p.name}:${p.track_count ?? 0}`).join(",")}`;
      if (signature === lastSignature) return;
      lastSignature = signature;
      renderPlaylists(state.playlists, activeId);
    },
  };
}
