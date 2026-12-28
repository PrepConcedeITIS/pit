// Settings: server & account info, playback behavior, language, about.
// Reconnect opens the connect screen through main.ts.

import { api, errorMessage } from "../api";
import { app } from "../app-state";
import { getLocale, setLocale, t } from "../i18n";
import { el } from "../components/dom";
import { modalButton, openModal } from "../components/modal";
import { toast } from "../components/toast";
import { startInstall } from "../components/update-offer";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { AboutInfo, AppStatus, CloseBehavior, ControlStatusDto, LogsInfo, Settings as SettingsDto, UpdateInfo } from "../types";
import { page, type ViewHandle } from "./view";

const LOG_TAIL_BYTES = 256 * 1024;

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the legacy textarea route (older webviews/permissions).
  }
  try {
    const area = el("textarea", { class: "clipboard-fallback" });
    area.value = text;
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  } catch {
    return false;
  }
}

export interface SettingsCallbacks {
  /** Open the connect screen (reconnect / switch account). */
  reconnect: (serverUrl: string) => void;
}

export function createSettingsView(callbacks: SettingsCallbacks): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = "settings";
  // Keep the control-endpoint status line fresh (the rebind after a port /
  // toggle change is asynchronous); cleared when the view is destroyed.
  const statusTimer = setInterval(() => {
    void refreshControlStatus();
  }, 3000);

  const pageEl = el("div", { class: "settings-page" });
  parts.scroll.appendChild(pageEl);

  let settings: SettingsDto | null = null;
  let about: AboutInfo | null = null;
  let logs: LogsInfo | null = null;
  let controlStatus: ControlStatusDto | null = null;
  let controlStatusEl: HTMLElement | null = null;

  function settingRow(labelKey: string, descKey: string | undefined, control: HTMLElement): HTMLElement {
    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-label" }, [
        el("strong", { text: t(labelKey) }),
        descKey ? el("span", { text: t(descKey) }) : null,
      ]),
      el("div", { class: "setting-control" }, [control]),
    ]);
  }

  function switchButton(on: boolean, toggle: (next: boolean) => Promise<void>): HTMLElement {
    const button = el("button", {
      class: on ? "switch on" : "switch",
      type: "button",
      role: "switch",
      "aria-checked": on ? "true" : "false",
    });
    button.addEventListener("click", () => void toggle(!on));
    return button;
  }

  async function save(patch: Partial<SettingsDto>): Promise<void> {
    if (!settings) return;
    const next = { ...settings, ...patch };
    try {
      const saved = await api.settingsUpdate(next);
      if (disposed) return;
      settings = saved;
      const status = app.get().status;
      if (status) app.set({ status: { ...status, settings: saved } as AppStatus });
      toast(t("settings.saved"));
      render();
      void refreshControlStatus();
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  }

  const accountCard = el("div", { class: "settings-card" });
  const playbackCard = el("div", { class: "settings-card" });
  const controlCard = el("div", { class: "settings-card" });
  const updatesCard = el("div", { class: "settings-card" });
  const logsCard = el("div", { class: "settings-card" });
  const aboutCard = el("div", { class: "settings-card" });
  pageEl.append(accountCard, playbackCard, controlCard, updatesCard, logsCard, aboutCard);

  function renderLogsCard(): void {
    logsCard.replaceChildren(
      el("h2", { text: t("settings.logs") }),
      el("p", { text: t("settings.logsDesc") }),
    );
    if (logs) {
      const kv = el("dl", { class: "kv" });
      kv.appendChild(el("dt", { text: t("settings.logPath") }));
      kv.appendChild(el("dd", {}, [el("code", { text: logs.path })]));
      logsCard.appendChild(kv);
    }
    logsCard.appendChild(
      el("div", { class: "settings-actions" }, [
        modalButton(t("settings.logShow"), { primary: true, onClick: () => void showLogs() }),
        modalButton(t("settings.logCopy"), { ghost: true, onClick: () => void copyLogs() }),
        modalButton(t("settings.logOpenDir"), { ghost: true, onClick: () => void openLogsFolder() }),
      ]),
    );
  }

  async function openLogsFolder(): Promise<void> {
    try {
      await api.openLogsDir();
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  }

  async function copyLogs(): Promise<void> {
    try {
      const text = await api.logsTail(LOG_TAIL_BYTES);
      if (!text.trim()) {
        toast(t("settings.logsEmpty"));
        return;
      }
      const ok = await copyText(text);
      toast(ok ? t("settings.logCopied") : t("settings.logCopyFailed"), ok ? undefined : { error: true });
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  }

  async function showLogs(): Promise<void> {
    let text: string;
    try {
      text = await api.logsTail(LOG_TAIL_BYTES);
    } catch (err) {
      toast(errorMessage(err), { error: true });
      return;
    }
    const viewer = el("pre", { class: "log-view", text: text.trim() ? text : t("settings.logsEmpty") });

    const refresh = async (): Promise<void> => {
      try {
        const next = await api.logsTail(LOG_TAIL_BYTES);
        if (!next.trim()) {
          viewer.textContent = t("settings.logsEmpty");
          return;
        }
        const stickToBottom = viewer.scrollHeight - viewer.scrollTop - viewer.clientHeight < 24;
        viewer.textContent = next;
        if (stickToBottom) viewer.scrollTop = viewer.scrollHeight;
      } catch (err) {
        toast(errorMessage(err), { error: true });
      }
    };

    const copyFromModal = async (): Promise<void> => {
      const current = viewer.textContent ?? "";
      if (!current.trim() || current === t("settings.logsEmpty")) {
        toast(t("settings.logsEmpty"));
        return;
      }
      const ok = await copyText(current);
      toast(ok ? t("settings.logCopied") : t("settings.logCopyFailed"), ok ? undefined : { error: true });
    };

    openModal({
      title: t("settings.logsTitle"),
      body: viewer,
      wide: true,
      foot: [
        modalButton(t("settings.logsRefresh"), { ghost: true, onClick: () => void refresh() }),
        modalButton(t("settings.logCopy"), { primary: true, onClick: () => void copyFromModal() }),
      ],
    });
  }

  function buildText(info: AboutInfo): string {
    const parts: string[] = [];
    if (info.build_number > 0) parts.push(`#${info.build_number}`);
    if (info.build_commit) parts.push(info.build_commit);
    if (info.build_epoch > 0) {
      parts.push(new Date(info.build_epoch * 1000).toISOString().slice(0, 10));
    }
    return parts.length ? parts.join(" · ") : t("settings.buildDev");
  }

  function renderUpdatesCard(): void {
    updatesCard.replaceChildren(
      el("h2", { text: t("settings.updates") }),
      el("p", { text: t("settings.updatesDesc") }),
    );
    if (about) {
      const kv = el("dl", { class: "kv" });
      kv.appendChild(el("dt", { text: t("settings.build") }));
      kv.appendChild(el("dd", {}, [buildText(about)]));
      updatesCard.appendChild(kv);
    }
    const statusEl = el("p", { class: "muted update-status", text: t("settings.updatesIdle") });
    let checking = false;
    const checkBtn = modalButton(t("settings.checkUpdates"), {
      primary: true,
      onClick: () => {
        if (checking) return;
        checking = true;
        statusEl.textContent = t("settings.updatesChecking");
        void (async () => {
          try {
            const info: UpdateInfo = await api.checkForUpdates();
            if (disposed) return;
            if (info.available) {
              const label =
                info.latest_build != null
                  ? t("settings.updateAvailable", { build: info.latest_build })
                  : t("settings.updateAvailableNoNumber");
              const children: ChildNode[] = [document.createTextNode(`${label} `)];
              if (info.download_url) {
                const installUrl = info.download_url;
                children.push(
                  modalButton(t("update.install"), {
                    primary: true,
                    onClick: () => void startInstall(installUrl),
                  }),
                );
              }
              const openBtn = modalButton(t("settings.openDownloadPage"), {
                onClick: () =>
                  void api.openReleaseUrl(info.release_url).catch((err) =>
                    toast(errorMessage(err), { error: true }),
                  ),
              });
              children.push(openBtn);
              statusEl.replaceChildren(...children);
            } else {
              statusEl.textContent = t("settings.updatesUpToDate");
            }
          } catch (err) {
            if (!disposed) statusEl.textContent = errorMessage(err);
          } finally {
            checking = false;
          }
        })();
      },
    });
    updatesCard.appendChild(el("div", { class: "settings-actions" }, [checkBtn]));
    updatesCard.appendChild(statusEl);
  }

  function controlStatusText(status: ControlStatusDto | null): string {
    if (!status) return t("settings.controlStatusUnknown");
    if (!status.enabled) return t("settings.controlDisabled");
    if (status.running)
      return t("settings.controlListening", { addr: `127.0.0.1:${status.port}` });
    return t("settings.controlError", { error: status.error ?? t("common.unknown") });
  }

  async function refreshControlStatus(): Promise<void> {
    try {
      controlStatus = await api.controlStatus();
    } catch {
      controlStatus = null;
    }
    if (controlStatusEl && !disposed) {
      controlStatusEl.textContent = controlStatusText(controlStatus);
    }
  }

  function renderControlCard(): void {
    controlCard.replaceChildren(
      el("h2", { text: t("settings.control") }),
      el("p", { text: t("settings.controlDesc") }),
    );
    controlCard.appendChild(
      settingRow(
        t("settings.controlEnabled"),
        t("settings.controlEnabledDesc"),
        switchButton(settings?.control_enabled ?? true, (next) => save({ control_enabled: next })),
      ),
    );
    const portInput = el("input", {
      class: "input",
      type: "number",
      min: "1",
      max: "65535",
      step: "1",
      value: String(settings?.control_port ?? 8791),
      "aria-label": t("settings.controlPort"),
    });
    portInput.addEventListener("change", () => {
      const port = parseInt(portInput.value, 10);
      if (!Number.isFinite(port) || port < 1 || port > 65535) {
        portInput.value = String(settings?.control_port ?? 8791);
        toast(t("settings.controlPortInvalid"), { error: true });
        return;
      }
      void save({ control_port: port });
    });
    controlCard.appendChild(
      settingRow(t("settings.controlPort"), t("settings.controlPortDesc"), portInput),
    );
    controlStatusEl = el("p", {
      class: "muted control-status",
      text: controlStatusText(controlStatus),
    });
    controlCard.appendChild(controlStatusEl);
  }

  function render(): void {
    if (!settings || disposed) return;

    // ----- server & account -----
    accountCard.replaceChildren(
      el("h2", { text: t("settings.account") }),
      el("p", { text: t("settings.accountDesc") }),
    );
    accountCard.appendChild(
      settingRow(t("settings.serverUrl"), undefined, el("span", { class: "muted", text: settings.server_url })),
    );
    const who = settings.username ?? settings.last_username ?? "";
    if (who) {
      accountCard.appendChild(settingRow(t("settings.connectedAs"), undefined, el("span", { class: "muted", text: who })));
    }
    if (settings.device_expires_at) {
      accountCard.appendChild(
        settingRow(t("settings.deviceExpires"), undefined, el("span", { class: "muted", text: settings.device_expires_at })),
      );
    }
    if (settings.device_profile) {
      accountCard.appendChild(
        settingRow(t("settings.deviceProfile"), undefined, el("span", { class: "muted", text: settings.device_profile })),
      );
    }
    const reconnectBtn = modalButton(t("settings.reconnect"), {
      onClick: () => callbacks.reconnect(settings?.server_url ?? ""),
    });
    accountCard.appendChild(
      el("div", { class: "setting-row" }, [
        el("div", { class: "setting-label" }, [
          el("strong", { text: t("settings.switchProfile") }),
          el("span", { text: t("settings.switchProfileDesc") }),
        ]),
        el("div", { class: "setting-control" }, [reconnectBtn]),
      ]),
    );

    // ----- playback & behavior -----
    playbackCard.replaceChildren(
      el("h2", { text: t("settings.playback") }),
      el("p", { text: t("settings.playbackDesc") }),
    );
    const closeSelect = el("select", { class: "select" });
    for (const option of [
      { value: "tray" as CloseBehavior, label: t("settings.closeTray") },
      { value: "quit" as CloseBehavior, label: t("settings.closeQuit") },
    ]) {
      const opt = el("option", { value: option.value, text: option.label });
      if (settings.close_behavior === option.value) opt.selected = true;
      closeSelect.appendChild(opt);
    }
    closeSelect.addEventListener("change", () => {
      void save({ close_behavior: closeSelect.value as CloseBehavior });
    });
    playbackCard.appendChild(settingRow(t("settings.closeBehavior"), t("settings.closeBehaviorDesc"), closeSelect));

    playbackCard.appendChild(
      settingRow(
        t("settings.notifications"),
        t("settings.notificationsDesc"),
        switchButton(settings.notifications, (next) => save({ notifications: next })),
      ),
    );

    const langSelect = el("select", { class: "select" });
    for (const option of [
      { value: "en", label: "English" },
      { value: "ru", label: "Русский" },
    ]) {
      const opt = el("option", { value: option.value, text: option.label });
      if (getLocale() === option.value) opt.selected = true;
      langSelect.appendChild(opt);
    }
    langSelect.addEventListener("change", () => {
      const locale = langSelect.value === "ru" ? "ru" : "en";
      // Persist first; setLocale triggers the main.ts page reload, which
      // would otherwise interrupt the save.
      void save({ language: locale }).then(() => {
        if (getLocale() !== locale) setLocale(locale);
      });
    });
    playbackCard.appendChild(settingRow(t("settings.language"), t("settings.languageDesc"), langSelect));

    // ----- about -----
    aboutCard.replaceChildren(
      el("h2", { text: t("settings.about") }),
      el("p", { text: t("settings.aboutDesc") }),
      el("p", { class: "about-text", text: t("about.description") }),
    );
    if (about) {
      const kv = el("dl", { class: "kv" });
      kv.appendChild(el("dt", { text: t("settings.version") }));
      kv.appendChild(el("dd", {}, [about.app_version]));
      kv.appendChild(el("dt", { text: t("settings.engine") }));
      kv.appendChild(el("dd", {}, [about.mpv_version ? `mpv ${about.mpv_version}` : t("common.unknown")]));
      if (about.mpv_path) {
        kv.appendChild(el("dt", { text: t("settings.mpvPath") }));
        kv.appendChild(el("dd", {}, [el("code", { text: about.mpv_path })]));
      }
      kv.appendChild(el("dt", { text: t("settings.mpvLicense") }));
      kv.appendChild(el("dd", {}, [about.mpv_license]));
      kv.appendChild(el("dt", { text: t("about.bundle") }));
      kv.appendChild(el("dd", {}, [about.bundle_id]));
      aboutCard.appendChild(kv);
      if (about.mpv_source_url) {
        aboutCard.appendChild(
          el("p", { class: "about-text" }, [t("about.sourceOffer"), ": ", el("code", { text: about.mpv_source_url })]),
        );
      }
    }

    renderControlCard();
    renderUpdatesCard();
    renderLogsCard();
  }

  void (async () => {
    try {
      const [status, aboutInfo, logsInfo] = await Promise.all([
        api.status(),
        api.aboutGet(),
        api.logsInfo().catch(() => null),
      ]);
      if (disposed) return;
      settings = status.settings;
      about = aboutInfo;
      logs = logsInfo;
      render();
      recallScroll(scrollKey, parts.scroll);
      void refreshControlStatus();
    } catch {
      // The shell banner surfaces real errors; the card just stays empty.
      if (!disposed) renderLogsCard();
    }
  })();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      clearInterval(statusTimer);
      rememberScroll(scrollKey, parts.scroll);
    },
  };
}
