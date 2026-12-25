// Top bar: back/forward navigation, global search box, language toggle,
// the queue panel switch and the window controls (the window is frameless —
// `decorations: false` — so minimize/maximize/close live here). The bar
// itself is a Tauri drag region; buttons and the input block dragging.

import { goBack, goForward, navigate, toggleQueue } from "../app-state";
import { getLocale, setLocale, t } from "../i18n";
import { el } from "./dom";
import { icon } from "./icons";
import { createWindowControls } from "./window-controls";

export interface TopbarHandle {
  el: HTMLElement;
  update(state: { canGoBack: boolean; canGoForward: boolean; queueOpen: boolean; route: { view: string; query?: string } }): void;
}

export function createTopbar(): TopbarHandle {
  const bar = el("header", { class: "topbar", "data-tauri-drag-region": "" });

  const backButton = el("button", { class: "round-btn", type: "button", "aria-label": t("common.back"), disabled: true });
  backButton.appendChild(icon("chevronLeft"));
  backButton.addEventListener("click", () => goBack());

  const forwardButton = el("button", { class: "round-btn", type: "button", "aria-label": t("common.open"), disabled: true });
  forwardButton.appendChild(icon("chevronRight"));
  forwardButton.addEventListener("click", () => goForward());

  const arrows = el("div", { class: "nav-arrows" }, [backButton, forwardButton]);

  const searchInput = el("input", {
    type: "text",
    placeholder: t("common.search"),
    "aria-label": t("nav.search"),
  });
  const searchIcon = icon("search");
  const searchBox = el("div", { class: "search-box" }, [searchIcon, searchInput]);
  searchInput.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    const query = searchInput.value.trim();
    if (!query) return;
    // Typing in the box while already searching replaces the search entry
    // instead of piling up history.
    navigate({ view: "search", query }, { replace: searchInput.dataset.route === "search" });
  });

  const spacer = el("div", { class: "topbar-spacer" });

  const langPill = el("button", { class: "lang-pill", type: "button", "aria-label": "Language" });
  function renderLangPill(): void {
    langPill.textContent = getLocale() === "ru" ? "RU" : "EN";
  }
  renderLangPill();
  langPill.addEventListener("click", () => {
    setLocale(getLocale() === "ru" ? "en" : "ru");
    renderLangPill();
  });

  const queueButton = el("button", { class: "icon-btn", type: "button", "aria-label": t("player.queue"), title: t("nav.queue") });
  queueButton.appendChild(icon("list"));
  queueButton.addEventListener("click", () => toggleQueue());

  // Window controls (frameless window); see window-controls.ts.
  bar.append(arrows, searchBox, spacer, langPill, queueButton, createWindowControls());

  // Expose the input so main.ts can focus it with the `/` shortcut.
  (bar as HTMLElement & { searchInput(): HTMLInputElement }).searchInput = () => searchInput;

  return {
    el: bar,
    update(state) {
      backButton.disabled = !state.canGoBack;
      forwardButton.disabled = !state.canGoForward;
      queueButton.classList.toggle("active", state.queueOpen);
      if (state.route.view === "search" && typeof state.route.query === "string") {
        if (document.activeElement !== searchInput && searchInput.value !== state.route.query) {
          searchInput.value = state.route.query;
        }
      }
      searchInput.dataset.route = state.route.view;
    },
  };
}

export function focusSearchInput(bar: HTMLElement): void {
  const withSearch = bar as HTMLElement & { searchInput(): HTMLInputElement };
  if (typeof withSearch.searchInput === "function") {
    withSearch.searchInput().focus();
  }
}
