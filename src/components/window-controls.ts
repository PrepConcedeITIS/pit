// Window controls for the frameless window (decorations: false): minimize,
// maximize/restore and close. Shared by the top bar and the connect screen.
// The buttons are <button>s, so the Tauri drag-region script never starts a
// drag from them even when their container is a drag region.

import { api } from "../api";
import { t } from "../i18n";
import { el } from "./dom";
import { icon } from "./icons";

export function createWindowControls(): HTMLElement {
  const minimizeButton = el("button", {
    class: "icon-btn win-btn",
    type: "button",
    "aria-label": t("window.minimize"),
    title: t("window.minimize"),
  });
  minimizeButton.appendChild(icon("minus"));
  minimizeButton.addEventListener("click", () => void api.windowMinimize());

  const maximizeButton = el("button", {
    class: "icon-btn win-btn",
    type: "button",
    "aria-label": t("window.maximize"),
    title: t("window.maximize"),
  });
  maximizeButton.appendChild(icon("square"));
  maximizeButton.addEventListener("click", () => {
    void api.windowToggleMaximize().then((maximized) => {
      maximizeButton.replaceChildren(icon(maximized ? "squares" : "square"));
      const key = maximized ? "window.restore" : "window.maximize";
      maximizeButton.setAttribute("aria-label", t(key));
      maximizeButton.title = t(key);
    });
  });

  const closeButton = el("button", {
    class: "icon-btn win-btn win-close",
    type: "button",
    "aria-label": t("window.close"),
    title: t("window.close"),
  });
  closeButton.appendChild(icon("x"));
  closeButton.addEventListener("click", () => void api.windowClose());

  return el("div", { class: "win-controls" }, [minimizeButton, maximizeButton, closeButton]);
}