// Album detail: header with cover, play/queue/radio/favorite actions and the
// album's track list.

import {
  playAlbum,
  playTracks,
  radioFromAlbum,
  toggleFavoriteAlbum,
  toggleFavoriteTrack,
  trackMenuItems,
} from "../actions";
import { api, errorMessage } from "../api";
import { navigate } from "../app-state";
import { t } from "../i18n";
import { artworkImg } from "../components/artwork";
import { emptyState, loadingBlock } from "../components/cards";
import { el } from "../components/dom";
import { icon, type IconName } from "../components/icons";
import { modalButton } from "../components/modal";
import { createTrackList, type TrackListHandle } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { Track, TrackListOptions } from "../types";
import { page, pageHeader, type ViewHandle } from "./view";

export function createAlbumView(artist: string, album: string): ViewHandle {
  const parts = page();
  let disposed = false;
  // Scroll memory key: stable per album, so going back restores the offset.
  const scrollKey = `album:${artist}|${album}`;

  const coverSlot = el("div", {});
  coverSlot.appendChild(artworkImg({ path: null, className: "cover-large", icon: "disc" }));

  const listHost = el("div", { class: "view" });
  listHost.appendChild(loadingBlock());

  const actions = el("div", { class: "action-row" });
  const artistLink = el("span", { class: "link", text: artist });
  artistLink.addEventListener("click", () => navigate({ view: "artist", artist }));
  const header = pageHeader({
    cover: coverSlot,
    eyebrow: t("album.album"),
    title: album,
    subtitle: artistLink,
    actions: [],
  });
  header.appendChild(actions);
  parts.scroll.append(header, listHost);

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

  function actionButton(iconName: IconName, labelKey: string, primary: boolean, run: () => void): HTMLElement {
    const button = modalButton(t(labelKey), { primary, ghost: !primary });
    button.prepend(icon(iconName));
    button.addEventListener("click", run);
    return button;
  }

  actions.append(
    actionButton("play", "album.play", true, () => {
      void playAlbum(artist, album).catch((err) => toast(errorMessage(err), { error: true }));
    }),
    actionButton("plus", "album.queueEnd", false, () => {
      const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
      void api.queueAdd({ trackIds: ids, position: "end" }).catch((err) => toast(errorMessage(err), { error: true }));
    }),
    actionButton("radio", "album.radio", false, () => {
      void radioFromAlbum(artist, album);
    }),
    actionButton("heart", "album.favorite", false, () => {
      void toggleFavoriteAlbum(artist, album);
    }),
  );

  void (async () => {
    try {
      const reply = await api.library({ artist, album, limit: 500 });
      if (disposed) return;
      tracks = reply.tracks ?? [];
      if (tracks.length === 0) {
        listHost.replaceChildren(emptyState(t("album.notFound"), undefined, "disc"));
        return;
      }
      const first = tracks[0];
      const coverPath = first.artwork ?? (first.id ?? first.track_id ? `/api/artwork/${first.id ?? first.track_id}` : null);
      coverSlot.replaceChildren(artworkImg({ path: coverPath, className: "cover-large", icon: "disc" }));
      listHost.replaceChildren(list.el);
      list.update(trackOptions());
      recallScroll(scrollKey, parts.scroll);
    } catch (err) {
      if (disposed) return;
      listHost.replaceChildren(emptyState(t("album.notFound"), errorMessage(err), "alert"));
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
