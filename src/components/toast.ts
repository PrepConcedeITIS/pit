// Transient bottom-right notifications (action confirmations, failures).

import { el } from "./dom";

let stack: HTMLElement | null = null;

function ensureStack(): HTMLElement {
  if (!stack || !stack.isConnected) {
    stack = el("div", { class: "toast-stack" });
    document.body.appendChild(stack);
  }
  return stack;
}

export interface ToastOptions {
  error?: boolean;
  timeout?: number;
}

export function toast(message: string, opts?: ToastOptions): void {
  const stackEl = ensureStack();
  const item = el("div", {
    class: opts?.error ? "toast error" : "toast",
    text: message,
    role: "status",
  });
  stackEl.appendChild(item);
  // Keep at most a few toasts on screen.
  while (stackEl.children.length > 4) {
    stackEl.firstElementChild?.remove();
  }
  const timeout = opts?.timeout ?? 3500;
  window.setTimeout(() => item.remove(), timeout);
}