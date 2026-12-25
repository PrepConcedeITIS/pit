// Shared view scaffolding: every view is a factory returning a handle with
// its root element and a destroy() cleanup. main.ts swaps views on route
// changes and calls destroy() on the outgoing view.

import { createScope, el, type Scope } from "../components/dom";

export interface ViewHandle {
  el: HTMLElement;
  destroy(): void;
}

export interface ViewContext {
  scope: Scope;
}

/** The scrollable page body plus a fixed header slot. */
export interface PageParts {
  root: HTMLElement;
  scroll: HTMLElement;
}

export function page(): PageParts {
  const root = el("div", { class: "view" });
  const scroll = el("div", { class: "view-scroll" });
  root.appendChild(scroll);
  return { root, scroll };
}

export function newScope(): Scope {
  return createScope();
}

/** Big detail-page header: cover, eyebrow, title, subtitle, action row. */
export interface HeaderOptions {
  cover: HTMLElement;
  eyebrow: string;
  title: string;
  subtitle?: HTMLElement | string;
  actions?: HTMLElement[];
}

export function pageHeader(opts: HeaderOptions): HTMLElement {
  const meta = el("div", { class: "header-meta" }, [
    el("div", { class: "eyebrow", text: opts.eyebrow }),
    el("h1", { class: "page-title", text: opts.title }),
    typeof opts.subtitle === "string"
      ? el("div", { class: "page-subtitle", text: opts.subtitle })
      : opts.subtitle
        ? el("div", { class: "page-subtitle" }, [opts.subtitle])
        : null,
  ]);
  const header = el("div", { class: "view-header-row" }, [opts.cover, meta]);
  const container = el("div", {});
  container.appendChild(header);
  if (opts.actions && opts.actions.length > 0) {
    container.appendChild(el("div", { class: "action-row" }, opts.actions));
  }
  return container;
}
