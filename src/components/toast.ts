// Transient bottom-right notifications (action confirmations, failures).
// `sticky` keeps a toast until it is removed by hand; `action` adds a button
// (the update flow offers install/restart through it).

import { el } from "./dom";

let stack: HTMLElement | null = null;

function ensureStack(): HTMLElement {
  if (!stack || !stack.isConnected) {
    stack = el("div", { class: "toast-stack" });
    document.body.appendChild(stack);
  }
  return stack;
}

export interface ToastAction {
  label: string;
  onClick: () => void;
}

export interface ToastOptions {
  error?: boolean;
  /** Auto-dismiss delay in ms (default 3500); ignored for sticky toasts. */
  timeout?: number;
  /** Never auto-dismiss (update prompts, installer launch). */
  sticky?: boolean;
  action?: ToastAction;
}

export interface ToastHandle {
  remove(): void;
}

export function toast(message: string, opts?: ToastOptions): ToastHandle {
  const stackEl = ensureStack();
  const classes = ["toast"];
  if (opts?.error) classes.push("error");
  if (opts?.sticky) classes.push("sticky");
  const item = el("div", { class: classes.join(" "), role: "status" });
  item.appendChild(el("span", { class: "toast-text", text: message }));
  const remove = (): void => {
    item.remove();
  };
  if (opts?.action) {
    const action = opts.action;
    const button = el("button", { class: "toast-action", type: "button" });
    button.appendChild(el("span", { text: action.label }));
    button.addEventListener("click", () => {
      remove();
      action.onClick();
    });
    item.appendChild(button);
  }
  stackEl.appendChild(item);
  // Keep at most a few toasts on screen.
  while (stackEl.children.length > 4) {
    stackEl.firstElementChild?.remove();
  }
  if (!opts?.sticky) {
    const timeout = opts?.timeout ?? 3500;
    window.setTimeout(() => item.remove(), timeout);
  }
  return { remove };
}
