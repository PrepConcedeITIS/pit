// Mix detail: one "Made for you" mix as a track list.

import { playTracks, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { formatCount, t } from "../i18n";
import { artworkImg } from "../components/artwork";
import { emptyState, loadingBlock } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { createTrackList, type TrackListHandle } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { Track, TrackListOptions } from "../types";
import { page, type ViewHandle } from "./view";

export function createMixView(kind: string): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = `mix:${kind}`;

  const coverSlot = el("div", {});
  coverSlot.appendChild(artworkImg({ path: null, className: "cover-large", icon: "music" }));
  const title = el("h1", { class: "page-title", text: t("common.loading") });
  const subtitle = el("div", { class: "page-subtitle" });
  const header = el("div", { class: "view-header-row" }, [
    coverSlot,
    el("div", { class: "header-meta" }, [
      el("div", { class: "eyebrow", text: t("playlist.mix") }),
      title,
      subtitle,
    ]),
  ]);

  const playButton = el("button", { class: "btn primary", type: "button" });
  playButton.appendChild(icon("play"));
  playButton.appendChild(el("span", { text: t("common.play") }));
  playButton.disabled = true;
  playButton.addEventListener("click", () => {
    void api.mixPlay(kind).catch((err) => toast(errorMessage(err), { error: true }));
  });
  const actions = el("div", { class: "action-row" }, [playButton]);

  const listHost = el("div", { class: "view" });
  listHost.appendChild(loadingBlock());
  parts.scroll.append(header, actions, listHost);

  let tracks: Track[] = [];
  const list: TrackListHandle = createTrackList();

  function trackOptions(): TrackListOptions {
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    return {
      tracks,
      onPlay: (index) => void playTracks(ids, index),
      onToggleLike: (track) => void toggleFavoriteTrack(track),
      contextTrack: (track) => trackMenuItems(track),
    };
  }

  void (async () => {
    try {
      const reply = await api.mixTracks(kind);
      if (disposed) return;
      tracks = reply.tracks ?? [];
      title.textContent = reply.name || kind;
      const count = reply.count ?? tracks.length;
      if (count > 0) subtitle.textContent = formatCount(count, "tracks");

      const first = tracks[0];
      const coverPath = first
        ? first.artwork ?? (first.id ?? first.track_id ? `/api/artwork/${first.id ?? first.track_id}` : null)
        : null;
      coverSlot.replaceChildren(artworkImg({ path: coverPath, className: "cover-large", icon: "music" }));

      playButton.disabled = tracks.length === 0;
      listHost.replaceChildren(list.el);
      list.update(trackOptions());
      recallScroll(scrollKey, parts.scroll);
    } catch (err) {
      if (disposed) return;
      listHost.replaceChildren(emptyState(t("home.loadFailed"), errorMessage(err), "alert"));
    }
  })();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      rememberScroll(scrollKey, parts.scroll);
      list.destroy();
    },
  };
}
