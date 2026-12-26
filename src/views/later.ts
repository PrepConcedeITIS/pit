// Listen Later: the queue-to-list shelf with play-all, playlist creation and
// per-row remove.

import { playTracks, toggleFavoriteTrack, toggleLaterTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { loadPlaylists, navigate } from "../app-state";
import { t } from "../i18n";
import { emptyState, loadingBlock } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { simpleTrackList } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { Track, TrackListOptions } from "../types";
import { page, type ViewHandle } from "./view";

export function createLaterView(): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = "later";

  const playAll = el("button", { class: "btn primary", type: "button" });
  playAll.appendChild(icon("play"));
  playAll.appendChild(el("span", { text: t("later.play") }));
  const createPl = el("button", { class: "btn", type: "button" });
  createPl.appendChild(icon("list"));
  createPl.appendChild(el("span", { text: t("later.createPlaylist") }));
  createPl.addEventListener("click", () => {
    api
      .playlistFromLater()
      .then(async (playlist) => {
        toast(t("later.created"));
        await loadPlaylists();
        if (!disposed) navigate({ view: "playlist", id: playlist.id });
      })
      .catch((err) => toast(errorMessage(err), { error: true }));
  });

  const header = el("div", { class: "view-header-row" }, [
    el("div", { class: "header-meta" }, [
      el("div", { class: "eyebrow", text: t("nav.library") }),
      el("h1", { class: "page-title", text: t("later.title") }),
      el("div", { class: "action-row" }, [playAll, createPl]),
    ]),
  ]);

  const listHost = el("div", {});
  listHost.appendChild(loadingBlock());
  parts.scroll.append(header, listHost);

  let tracks: Track[] = [];

  function render(): void {
    if (disposed) return;
    if (tracks.length === 0) {
      listHost.replaceChildren(emptyState(t("later.empty"), t("later.emptyHint"), "clock"));
      playAll.disabled = true;
      return;
    }
    playAll.disabled = false;
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    const options: TrackListOptions = {
      tracks,
      onPlay: (index) => void playTracks(ids, index),
      onToggleLike: (track) => void toggleFavoriteTrack(track),
      contextTrack: (track) => trackMenuItems(track),
      removeAction: (track) => void toggleLaterTrack(track),
    };
    listHost.replaceChildren(simpleTrackList(tracks, options));
  }

  playAll.addEventListener("click", () => {
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    void playTracks(ids);
  });

  void (async () => {
    try {
      const reply = await api.laterList();
      if (disposed) return;
      tracks = (reply.tracks ?? [])
        .map((entry) => entry.stream)
        .filter((track): track is Track => Boolean(track));
      render();
      recallScroll(scrollKey, parts.scroll);
    } catch (err) {
      if (disposed) return;
      listHost.replaceChildren(emptyState(t("common.failed"), errorMessage(err), "alert"));
    }
  })();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      rememberScroll(scrollKey, parts.scroll);
    },
  };
}
