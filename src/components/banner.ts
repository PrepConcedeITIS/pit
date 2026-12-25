// Banner stack under the topbar: server offline, auth required, missing mpv
// and playback errors (all localized; Rust emits i18n keys, not prose).
//
// Priority: playback error > missing engine > offline > auth required.

import { api } from "../api";
import { navigate, refreshStatus } from "../app-state";
import { t } from "../i18n";
import type { PlayerState } from "../types";
import { el } from "./dom";
import { icon } from "./icons";

export type SystemBanner = "offline" | "auth" | null;

export interface BannerState {
  player: PlayerState;
  engineAvailable: boolean;
  system: SystemBanner;
}

interface BannerModel {
  kind: "warn" | "error";
  text: string;
  action?: { label: string; run: () => void };
}

export class BannerStack {
  readonly el: HTMLElement;
  private system: SystemBanner = null;
  private lastKey = "";

  constructor() {
    this.el = el("div", { class: "banner-stack hidden" });
  }

  /** Offline/auth banners are driven by server-status / auth events (main.ts). */
  setSystem(system: SystemBanner): void {
    this.system = system;
  }

  private model(state: BannerState): BannerModel | null {
    if (state.player.error) {
      const isNoMpv = state.player.error === "error.noMpv" || state.player.error === "playback.noMpv";
      return {
        kind: "error",
        text: t(state.player.error),
        action: isNoMpv ? undefined : { label: t("common.retry"), run: () => void api.playerSyncNow().catch(() => undefined) },
      };
    }
    if (!state.engineAvailable) return { kind: "warn", text: t("banner.engineMissing") };
    if (this.system === "offline") {
      return {
        kind: "warn",
        text: t("banner.offline"),
        action: { label: t("banner.retry"), run: () => void refreshStatus() },
      };
    }
    if (this.system === "auth") {
      return {
        kind: "warn",
        text: t("banner.authRequired"),
        action: { label: t("banner.signIn"), run: () => navigate({ view: "settings" }) },
      };
    }
    return null;
  }

  update(state: BannerState): void {
    const model = this.model(state);
    if (!model) {
      this.lastKey = "";
      this.el.classList.add("hidden");
      this.el.replaceChildren();
      return;
    }
    const key = `${model.kind}:${model.text}:${model.action?.label ?? ""}`;
    if (key === this.lastKey) return;
    this.lastKey = key;
    const banner = el("div", { class: `banner ${model.kind}` });
    banner.appendChild(icon("alert"));
    banner.appendChild(el("span", { class: "grow", text: model.text }));
    if (model.action) {
      const button = el("button", { type: "button", text: model.action.label });
      button.addEventListener("click", model.action.run);
      banner.appendChild(button);
    }
    this.el.classList.remove("hidden");
    this.el.replaceChildren(banner);
  }
}
