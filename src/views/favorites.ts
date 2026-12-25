// Favorites: favorited tracks (virtualized list) plus favorite artists and
// albums as card shelves.

import { playTracks, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { loadPlaylists, navigate } from "../app-state";
import { t } from "../i18n";
import { albumCard, artistCard, cardGrid, emptyState, loadingBlock, section } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { createTrackList, type TrackListHandle } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { Track, TrackListOptions } from "../types";
import { page, type ViewHandle } from "./view";

export function createFavoritesView(): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = "favorites";

  const playAll = el("button", { class: "btn primary", type: "button" });
  playAll.appendChild(icon("play"));
  playAll.appendChild(el("span", { text: t("favorites.play") }));
  const createPl = el("button", { class: "btn", type: "button" });
  createPl.appendChild(icon("list"));
  createPl.appendChild(el("span", { text: t("favorites.createPlaylist") }));
  createPl.addEventListener("click", () => {
    api
      .playlistFromFavorites()
      .then(async (playlist) => {
        toast(t("favorites.created"));
        await loadPlaylists();
        if (!disposed) navigate({ view: "playlist", id: playlist.id });
      })
      .catch((err) => toast(errorMessage(err), { error: true }));
  });
  const actions = el("div", { class: "action-row" }, [playAll, createPl]);

  const header = el("div", { class: "view-header-row" }, [
    el("div", { class: "header-meta" }, [
      el("div", { class: "eyebrow", text: t("nav.library") }),
      el("h1", { class: "page-title", text: t("favorites.title") }),
      actions,
    ]),
  ]);

  const listHost = el("div", { class: "view" });
  listHost.appendChild(loadingBlock());
  const artistsSection = section(t("favorites.artists"));
  const artistsHost = el("div", {});
  artistsSection.appendChild(artistsHost);
  const albumsSection = section(t("favorites.albums"));
  const albumsHost = el("div", {});
  albumsSection.appendChild(albumsHost);

  parts.scroll.append(header, listHost, artistsSection, albumsSection);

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

  playAll.addEventListener("click", () => {
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    void playTracks(ids);
  });

  void (async () => {
    try {
      const reply = await api.favoritesList();
      if (disposed) return;
      tracks = (reply.tracks ?? [])
        .map((entry) => entry.track)
        .filter((track): track is Track => Boolean(track));

      if (tracks.length === 0) {
        listHost.replaceChildren(emptyState(t("favorites.empty"), t("favorites.emptyHint"), "heart"));
      } else {
        listHost.replaceChildren(list.el);
        list.update(trackOptions());
      }
      playAll.disabled = tracks.length === 0;

      const artists = reply.artists ?? [];
      if (artists.length > 0) {
        artistsHost.replaceChildren(
          cardGrid(
            artists.map((row) =>
              artistCard(row, {
                onClick: () => navigate({ view: "artist", artist: row.artist }),
              }),
            ),
          ),
        );
      } else {
        artistsSection.classList.add("hidden");
      }

      const albums = reply.albums ?? [];
      if (albums.length > 0) {
        albumsHost.replaceChildren(
          cardGrid(
            albums.map((album) =>
              albumCard(album, {
                onClick: () => navigate({ view: "album", artist: album.artist, album: album.album }),
                onPlay: () => void api.playAlbum(album.artist, album.album).catch((err) => toast(errorMessage(err), { error: true })),
              }),
            ),
          ),
        );
      } else {
        albumsSection.classList.add("hidden");
      }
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
      list.destroy();
    },
  };
}
