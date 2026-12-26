// First-run / re-auth screen: server URL plus three sign-in modes (token,
// shared password, username+password → device token).

import { api, errorMessage } from "../api";
import { loadPlaylists, refreshFavoriteIds, refreshLaterIds, refreshStatus } from "../app-state";
import { t } from "../i18n";
import type { ConnectArgs } from "../types";
import logoUrl from "../assets/logo.png";
import { el } from "./dom";
import { createWindowControls } from "./window-controls";

export interface ConnectOptions {
  /** Pre-fill the server URL (e.g. when re-authenticating). */
  serverUrl?: string;
  /** Show the "session expired" lead instead of the first-run one. */
  needsAuth?: boolean;
  /** Called after a successful connection (main.ts flips the phase). */
  onConnected: () => void;
}

type Mode = ConnectArgs["mode"];

export function createConnectScreen(opts: ConnectOptions): HTMLElement {
  // The screen is a window drag region (frameless window) with the window
  // controls overlaid in the top-right corner.
  const screen = el("div", { class: "connect-screen", "data-tauri-drag-region": "" });
  screen.appendChild(createWindowControls());
  const card = el("div", { class: "connect-card" });

  const brandMark = el("div", { class: "brand-mark" });
  brandMark.appendChild(el("img", { class: "brand-logo", src: logoUrl, alt: "", draggable: "false" }));
  const brand = el("div", { class: "connect-brand" }, [
    brandMark,
    el("div", {}, [el("h1", { text: t("connect.title") })]),
  ]);
  const lead = el("p", {
    class: "connect-lead",
    text: opts.needsAuth ? t("connect.needsAuthLead") : t("connect.lead"),
  });

  card.append(brand, lead);

  // ----- mode tabs -----
  let mode: Mode = opts.needsAuth ? "userpass" : "token";
  const tabs = el("div", { class: "tabs" });
  const tabButtons: Array<{ mode: Mode; button: HTMLButtonElement }> = [];
  const MODE_LABELS: Record<Mode, string> = {
    token: t("connect.mode.token"),
    password: t("connect.mode.password"),
    userpass: t("connect.mode.userpass"),
  };
  for (const value of Object.keys(MODE_LABELS) as Mode[]) {
    const button = el("button", { class: "tab", type: "button", text: MODE_LABELS[value] });
    button.addEventListener("click", () => {
      mode = value;
      renderMode();
    });
    tabs.appendChild(button);
    tabButtons.push({ mode: value, button });
  }
  card.appendChild(tabs);

  // ----- shared server URL field -----
  const urlInput = el("input", {
    class: "input",
    type: "text",
    value: opts.serverUrl ?? "",
    placeholder: "http://127.0.0.1:8787",
  });
  const urlField = el("div", { class: "field" }, [
    el("label", { text: t("connect.serverUrl") }),
    urlInput,
    el("span", { class: "field-hint", text: t("connect.serverUrlHint") }),
  ]);
  card.appendChild(urlField);

  // ----- per-mode fields -----
  const tokenInput = el("input", { class: "input", type: "password", placeholder: t("connect.tokenPlaceholder") });
  const passwordInput = el("input", { class: "input", type: "password" });
  const usernameInput = el("input", { class: "input", type: "text", autocomplete: "username" });
  const profileInput = el("input", { class: "input", type: "text" });

  const modeBody = el("div", {});
  card.appendChild(modeBody);

  const errorBox = el("div", { class: "connect-error hidden" });
  const submitButton = el("button", { class: "btn primary connect-submit", type: "button", text: t("connect.submit") });
  const footer = el("div", { class: "connect-footer" }, [el("span", { text: t("connect.footer") })]);
  card.append(errorBox, submitButton, footer);
  screen.appendChild(card);

  function field(labelKey: string, input: HTMLInputElement, hintKey: string): HTMLElement {
    return el("div", { class: "field" }, [
      el("label", { text: t(labelKey) }),
      input,
      el("span", { class: "field-hint", text: t(hintKey) }),
    ]);
  }

  function renderMode(): void {
    for (const entry of tabButtons) entry.button.classList.toggle("active", entry.mode === mode);
    if (mode === "token") {
      modeBody.replaceChildren(field("connect.token", tokenInput, "connect.tokenHint"));
    } else if (mode === "password") {
      modeBody.replaceChildren(field("connect.password", passwordInput, "connect.passwordHint"));
    } else {
      modeBody.replaceChildren(
        field("connect.username", usernameInput, "connect.usernameHint"),
        field("connect.password", passwordInput, "connect.passwordAccountHint"),
        field("connect.profileId", profileInput, "connect.profileIdHint"),
      );
    }
  }
  renderMode();

  function showError(text: string): void {
    errorBox.textContent = text;
    errorBox.classList.remove("hidden");
  }

  function validateUrl(): string | null {
    const url = urlInput.value.trim();
    if (!/^https?:\/\/[^\s?#@]+/i.test(url)) return t("connect.errorUrl");
    return null;
  }

  submitButton.addEventListener("click", () => {
    errorBox.classList.add("hidden");
    const urlError = validateUrl();
    if (urlError) return showError(urlError);

    const args: ConnectArgs = { mode, serverUrl: urlInput.value.trim() };
    if (mode === "token") {
      const token = tokenInput.value.trim();
      if (!token) return showError(t("connect.errorToken"));
      args.token = token;
    } else if (mode === "password") {
      const password = passwordInput.value;
      if (!password) return showError(t("connect.errorPasswordEmpty"));
      args.password = password;
    } else {
      const username = usernameInput.value.trim();
      const password = passwordInput.value;
      if (!username) return showError(t("connect.errorUsername"));
      if (!password) return showError(t("connect.errorPasswordEmpty"));
      args.username = username;
      args.password = password;
      const profile = profileInput.value.trim();
      if (profile) args.profileId = profile;
    }

    submitButton.disabled = true;
    submitButton.textContent = t("connect.submitting");
    api
      .connect(args)
      .then((reply) => {
        if (!reply.connected) {
          showError(t("connect.errorToken"));
          return;
        }
        void Promise.all([refreshStatus(), loadPlaylists(), refreshFavoriteIds(), refreshLaterIds()]);
        opts.onConnected();
      })
      .catch((err) => {
        const shaped = err as { code?: string };
        if (shaped?.code === "auth") showError(t("connect.errorPassword"));
        else if (shaped?.code === "network") showError(t("connect.errorNetwork"));
        else showError(errorMessage(err));
      })
      .finally(() => {
        submitButton.disabled = false;
        submitButton.textContent = t("connect.submit");
      });
  });

  // Enter submits from any field.
  for (const input of [urlInput, tokenInput, passwordInput, usernameInput, profileInput]) {
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        submitButton.click();
      }
    });
  }
  // Autofocus the first empty required field.
  window.setTimeout(() => {
    if (mode === "token") tokenInput.focus();
    else if (mode === "password") passwordInput.focus();
    else usernameInput.focus();
  }, 0);

  return screen;
}
