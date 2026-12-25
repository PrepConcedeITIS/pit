// Modal dialogs: generic open/close, confirm and prompt helpers, plus the
// shared button factory. Backdrop click and Escape close; `onClose` reports
// dismissal so promise-based helpers can resolve `null`/`false`.

import { t } from "../i18n";
import { el, type ChildNodeLike } from "./dom";
import { icon } from "./icons";

export interface ModalHandle {
  el: HTMLElement;
  close(): void;
}

export interface ModalOptions {
  title: string;
  body: ChildNodeLike[] | ChildNodeLike;
  foot?: HTMLElement[];
  wide?: boolean;
  onClose?: () => void;
}

export function openModal(opts: ModalOptions): ModalHandle {
  const backdrop = el("div", { class: "modal-backdrop" });
  const modal = el("div", {
    class: opts.wide ? "modal wide" : "modal",
    role: "dialog",
    "aria-modal": "true",
  });

  const closeButton = el("button", {
    class: "icon-btn",
    type: "button",
    "aria-label": t("common.close"),
  });
  closeButton.appendChild(icon("x"));
  const head = el("div", { class: "modal-head" }, [el("h3", { text: opts.title }), closeButton]);
  const body = el(
    "div",
    { class: "modal-body" },
    Array.isArray(opts.body) ? (opts.body as ChildNodeLike[]) : [opts.body as ChildNodeLike],
  );
  modal.append(head, body);
  if (opts.foot && opts.foot.length > 0) {
    modal.appendChild(el("div", { class: "modal-foot" }, opts.foot));
  }
  backdrop.appendChild(modal);
  document.body.appendChild(backdrop);

  let closed = false;
  const close = (): void => {
    if (closed) return;
    closed = true;
    document.removeEventListener("keydown", onKey, true);
    backdrop.remove();
    opts.onClose?.();
  };
  const onKey = (event: KeyboardEvent): void => {
    if (event.key === "Escape") close();
  };
  document.addEventListener("keydown", onKey, true);
  closeButton.addEventListener("click", close);
  backdrop.addEventListener("mousedown", (event) => {
    if (event.target === backdrop) close();
  });
  return { el: modal, close };
}

export interface ModalButtonOptions {
  primary?: boolean;
  danger?: boolean;
  ghost?: boolean;
  small?: boolean;
  disabled?: boolean;
  onClick?: () => void;
}

export function modalButton(label: string, opts?: ModalButtonOptions): HTMLButtonElement {
  const classes = ["btn"];
  if (opts?.primary) classes.push("primary");
  if (opts?.danger) classes.push("danger");
  if (opts?.ghost) classes.push("ghost");
  if (opts?.small) classes.push("small");
  const button = el("button", { class: classes.join(" "), type: "button", text: label });
  if (opts?.disabled) button.disabled = true;
  if (opts?.onClick) button.addEventListener("click", opts.onClick);
  return button;
}

export function confirmDialog(opts: {
  title: string;
  body: string;
  confirmLabel?: string;
  danger?: boolean;
}): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    const settle = (value: boolean): void => {
      if (settled) return;
      settled = true;
      resolve(value);
    };
    const handle = openModal({
      title: opts.title,
      body: el("p", { text: opts.body }),
      foot: [
        modalButton(t("common.cancel"), {
          ghost: true,
          onClick: () => {
            settle(false);
            handle.close();
          },
        }),
        modalButton(opts.confirmLabel ?? t("common.confirm"), {
          danger: opts.danger,
          primary: !opts.danger,
          onClick: () => {
            settle(true);
            handle.close();
          },
        }),
      ],
      onClose: () => settle(false),
    });
  });
}

export interface PromptOptions {
  title: string;
  label?: string;
  value?: string;
  placeholder?: string;
  confirmLabel?: string;
  /** Return an error message to keep the dialog open, or null to accept. */
  validate?: (value: string) => string | null;
}

/** Single-text-input dialog; resolves the trimmed value or null on cancel. */
export function promptDialog(opts: PromptOptions): Promise<string | null> {
  return new Promise((resolve) => {
    let settled = false;
    const input = el("input", {
      class: "input",
      type: "text",
      value: opts.value ?? "",
      placeholder: opts.placeholder ?? "",
    });
    const errorBox = el("div", { class: "connect-error hidden" });
    const body = el("div", {}, [
      opts.label ? el("div", { class: "field", text: opts.label }) : null,
      el("div", { class: "field" }, [input]),
      errorBox,
    ]);

    const settle = (value: string | null): void => {
      if (settled) return;
      settled = true;
      resolve(value);
    };

    const submit = (): void => {
      const value = input.value.trim();
      const error = opts.validate?.(value) ?? null;
      if (error) {
        errorBox.textContent = error;
        errorBox.classList.remove("hidden");
        input.focus();
        return;
      }
      settle(value);
      handle.close();
    };

    const handle = openModal({
      title: opts.title,
      body,
      foot: [
        modalButton(t("common.cancel"), {
          ghost: true,
          onClick: () => {
            settle(null);
            handle.close();
          },
        }),
        modalButton(opts.confirmLabel ?? t("common.ok"), {
          primary: true,
          onClick: submit,
        }),
      ],
      onClose: () => settle(null),
    });

    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        submit();
      }
    });
    // Focus after the dialog is in the DOM.
    window.setTimeout(() => input.focus(), 0);
  });
}