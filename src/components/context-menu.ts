// Right-click / "more" context menus. One menu at a time, fixed-positioned,
// flipped to stay inside the viewport, dismissed on outside click / Escape /
// window blur.

import type { ContextItem } from "../types";
import { el } from "./dom";
import { icon, type IconName } from "./icons";

const EDGE = 8;

let openMenu: HTMLElement | null = null;
let detachFns: Array<() => void> = [];

export function closeContextMenu(): void {
  for (const detach of detachFns) detach();
  detachFns = [];
  openMenu?.remove();
  openMenu = null;
}

export function showContextMenu(x: number, y: number, items: ContextItem[]): void {
  if (items.length === 0) return;
  closeContextMenu();

  const menu = el("div", { class: "context-menu", role: "menu" });
  for (const item of items) {
    if (item.separator) {
      menu.appendChild(el("hr"));
      continue;
    }
    const button = el("button", { type: "button", role: "menuitem" });
    if (item.danger) button.classList.add("danger");
    if (item.icon) button.appendChild(icon(item.icon as IconName));
    button.appendChild(document.createTextNode(item.label ?? ""));
    button.addEventListener("click", () => {
      closeContextMenu();
      item.action?.();
    });
    menu.appendChild(button);
  }
  document.body.appendChild(menu);

  const rect = menu.getBoundingClientRect();
  const left = Math.min(x, window.innerWidth - rect.width - EDGE);
  const top = Math.min(y, window.innerHeight - rect.height - EDGE);
  menu.style.left = `${Math.max(EDGE, left)}px`;
  menu.style.top = `${Math.max(EDGE, top)}px`;

  openMenu = menu;
  const onPointerDown = (event: MouseEvent): void => {
    if (menu.contains(event.target as Node)) return;
    closeContextMenu();
  };
  const onKey = (event: KeyboardEvent): void => {
    if (event.key === "Escape") closeContextMenu();
  };
  const onBlur = (): void => closeContextMenu();
  document.addEventListener("mousedown", onPointerDown, true);
  document.addEventListener("keydown", onKey, true);
  window.addEventListener("blur", onBlur);
  detachFns = [
    () => document.removeEventListener("mousedown", onPointerDown, true),
    () => document.removeEventListener("keydown", onKey, true),
    () => window.removeEventListener("blur", onBlur),
  ];
}

/** Open a context menu at a mouse event (right-click handler). */
export function contextMenuFromEvent(event: MouseEvent, items: ContextItem[]): void {
  event.preventDefault();
  showContextMenu(event.clientX, event.clientY, items);
}

/** Open a context menu below an anchor element (the "more" button). */
export function contextMenuBelow(anchor: HTMLElement, items: ContextItem[]): void {
  const rect = anchor.getBoundingClientRect();
  showContextMenu(rect.left, rect.bottom + 4, items);
}