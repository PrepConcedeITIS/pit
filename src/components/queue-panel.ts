// Right-hand queue panel: now playing + up next. Clicking an upcoming item
// jumps the session to it; non-fixed sessions allow removing items and saving
// the queue to a playlist.

import { addTracksToPlaylistPicker, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { setQueueOpen } from "../app-state";
import { t } from "../i18n";
import { sourceLabelKey, trackArtist, trackKey, trackTitle } from "../lib/format";
import type { PlayerState, Track } from "../types";
import { artworkImg } from "./artwork";
import { contextMenuFromEvent } from "./context-menu";
import { el } from "./dom";
import { icon } from "./icons";
import { toast } from "./toast";

export interface QueuePanelHandle {
  el: HTMLElement;
  update(state: PlayerState): void;
}

export function createQueuePanel(): QueuePanelHandle {
  const panel = el("aside", { class: "queue-panel" });

  const closeButton = el("button", { class: "icon-btn", type: "button", "aria-label": t("common.close") });
  closeButton.appendChild(icon("x"));
  closeButton.addEventListener("click", () => setQueueOpen(false));

  const head = el("div", { class: "queue-head" }, [el("h2", { text: t("queue.title") }), closeButton]);
  const body = el("div", { class: "queue-body" });
  const foot = el("div", { class: "queue-foot" });
  panel.append(head, body, foot);

  let lastSignature = "";

  function currentItemRow(track: Track): HTMLElement {
    const item = el("div", { class: "queue-item current" });
    item.appendChild(artworkImg({ track, className: "track-art" }));
    item.appendChild(
      el("div", { class: "queue-meta" }, [
        el("div", { class: "queue-title", text: trackTitle(track) }),
        el("div", { class: "queue-sub", text: trackArtist(track) }),
      ]),
    );
    const like = el("button", { class: "icon-btn", type: "button", "aria-label": t("player.like") });
    like.appendChild(icon("heart"));
    like.addEventListener("click", (event) => {
      event.stopPropagation();
      void toggleFavoriteTrack(track);
    });
    item.appendChild(like);
    return item;
  }

  function upcomingRow(track: Track, index: number, removable: boolean): HTMLElement {
    const item = el("div", { class: "queue-item" });
    item.appendChild(artworkImg({ track, className: "track-art" }));
    const sourceKey = sourceLabelKey(track.source);
    const meta = el("div", { class: "queue-meta" }, [
      el("div", { class: "queue-title", text: trackTitle(track) }),
      el("div", { class: "queue-sub", text: trackArtist(track) }),
      sourceKey ? el("span", { class: "source-badge", text: t(sourceKey) }) : null,
    ]);
    item.appendChild(meta);

    if (removable) {
      const remove = el("button", { class: "icon-btn queue-remove", type: "button", "aria-label": t("queue.remove") });
      remove.appendChild(icon("x"));
      remove.addEventListener("click", (event) => {
        event.stopPropagation();
        api.queueRemove(index).catch((err) => toast(errorMessage(err), { error: true }));
      });
      item.appendChild(remove);
    } else {
      item.appendChild(el("span", {}));
    }

    item.addEventListener("click", () => {
      api.sessionJump(index).catch((err) => toast(errorMessage(err), { error: true }));
    });
    item.addEventListener("contextmenu", (event) => {
      const items = trackMenuItems(track);
      if (items.length > 0) contextMenuFromEvent(event as MouseEvent, items);
    });
    return item;
  }

  function renderFoot(state: PlayerState): void {
    if (!state.sessionId) {
      foot.replaceChildren(el("span", { class: "muted", text: t("queue.noSession") }));
      return;
    }
    if (state.fixed) {
      foot.replaceChildren(el("span", { class: "muted", text: t("queue.fixedList") }));
      return;
    }
    const saveButton = el("button", { class: "btn small", type: "button", text: t("queue.saveToPlaylist") });
    saveButton.addEventListener("click", () => {
      const ids = [state.current, ...state.queue]
        .filter((track): track is Track => track !== null)
        .map((track) => trackKey(track))
        .filter((id) => id > 0);
      addTracksToPlaylistPicker(ids);
    });
    foot.replaceChildren(saveButton);
  }

  function render(state: PlayerState): void {
    const signature = JSON.stringify({
      cur: state.current ? trackKey(state.current) : 0,
      q: state.queue.map((track) => trackKey(track)),
      fixed: state.fixed,
      session: state.sessionId,
      curTitle: state.current ? trackTitle(state.current) : "",
    });
    if (signature === lastSignature) return;
    lastSignature = signature;

    const fragment = document.createDocumentFragment();
    if (state.current) {
      fragment.appendChild(el("div", { class: "queue-section-label", text: t("queue.nowPlaying") }));
      fragment.appendChild(currentItemRow(state.current));
      if (state.queue.length > 0) {
        fragment.appendChild(el("div", { class: "queue-section-label", text: t("queue.upNext") }));
        state.queue.forEach((track, index) => {
          fragment.appendChild(upcomingRow(track, index, !state.fixed));
        });
      }
    } else if (state.queue.length > 0) {
      state.queue.forEach((track, index) => {
        fragment.appendChild(upcomingRow(track, index, !state.fixed));
      });
    } else {
      fragment.appendChild(el("div", { class: "queue-empty", text: t(state.sessionId ? "queue.empty" : "queue.noSession") }));
    }
    body.replaceChildren(fragment);
    renderFoot(state);
  }

  return {
    el: panel,
    update(state) {
      render(state);
    },
  };
}
