// Minimal DOM helpers — the app builds real DOM nodes by hand (no framework,
// no virtual DOM). Keep this file dependency-free except for i18n-free types.

export type ChildNodeLike = Node | string | number | null | undefined | false;

export interface Attrs {
  class?: string;
  text?: string;
  title?: string;
  type?: string;
  value?: string | number;
  placeholder?: string;
  href?: string;
  min?: string | number;
  max?: string | number;
  step?: string | number;
  disabled?: boolean;
  checked?: boolean;
  role?: string;
  "aria-label"?: string;
  "data-id"?: string;
  [key: string]: string | number | boolean | null | undefined;
}

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs?: Attrs,
  children?: ChildNodeLike[],
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  applyAttrs(node, attrs);
  appendChildren(node, children);
  return node;
}

export function applyAttrs(node: HTMLElement, attrs?: Attrs): void {
  if (!attrs) return;
  for (const [key, value] of Object.entries(attrs)) {
    if (value === null || value === undefined || value === false) continue;
    if (key === "class") {
      node.className = String(value);
    } else if (key === "text") {
      node.textContent = String(value);
    } else if (key === "disabled" || key === "checked") {
      if (value) (node as HTMLButtonElement & { checked?: boolean })[key] = true;
    } else if (key === "value" && node instanceof HTMLInputElement) {
      node.value = String(value);
    } else {
      node.setAttribute(key, String(value));
    }
  }
}

export function appendChildren(node: HTMLElement, children?: ChildNodeLike[]): void {
  if (!children) return;
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    node.appendChild(typeof child === "string" || typeof child === "number" ? document.createTextNode(String(child)) : child);
  }
}

/** Attach a listener; returns a detach function. */
export function on<E extends Event>(
  target: EventTarget,
  type: string,
  handler: (event: E) => void,
  options?: AddEventListenerOptions,
): () => void {
  target.addEventListener(type, handler as EventListener, options);
  return () => target.removeEventListener(type, handler as EventListener, options);
}

/**
 * Per-view lifecycle: collects cleanups (store subscriptions, timers,
 * listeners) and marks the view disposed so async callbacks can bail out.
 */
export interface Scope {
  disposed(): boolean;
  add(cleanup: () => void): void;
  dispose(): void;
}

export function createScope(): Scope {
  const cleanups: Array<() => void> = [];
  let gone = false;
  return {
    disposed: () => gone,
    add(cleanup) {
      if (gone) {
        cleanup();
        return;
      }
      cleanups.push(cleanup);
    },
    dispose() {
      if (gone) return;
      gone = true;
      for (const cleanup of cleanups.reverse()) {
        try {
          cleanup();
        } catch {
          // A failing cleanup must not break the rest of the teardown.
        }
      }
      cleanups.length = 0;
    },
  };
}

/** Subscribe to a store and auto-unsubscribe with the scope. */
export function watch<T extends object>(
  scope: Scope,
  store: { subscribe(listener: (state: T) => void): () => void },
  listener: (state: T) => void,
): void {
  scope.add(store.subscribe(listener));
}

export function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}