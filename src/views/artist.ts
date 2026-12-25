// Artist detail: header with photo, play/radio/favorite actions, popular
// tracks, albums grid and similar artists.

import { playArtist, playTracks, radioFromArtist, toggleFavoriteArtist, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { navigate } from "../app-state";
import { formatCount, t } from "../i18n";
import { artworkImg, artworkPathForCoverId } from "../components/artwork";
import { albumCard, artistCard, cardGrid, emptyState, loadingBlock, section } from "../components/cards";
import { el } from "../components/dom";
import { icon, type IconName } from "../components/icons";
import { modalButton } from "../components/modal";
import { simpleTrackList } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { AlbumRow, ArtistRow, Track } from "../types";
import { page, pageHeader, type ViewHandle } from "./view";

export function createArtistView(artist: string): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = `artist:${artist}`;

  const coverSlot = el("div", {});
  coverSlot.appendChild(artworkImg({ path: null, className: "cover-large round", icon: "user" }));

  const actions = el("div", { class: "action-row" });
  const subtitle = el("div", { class: "page-subtitle muted" });
  const header = pageHeader({
    cover: coverSlot,
    eyebrow: t("artist.artist"),
    title: artist,
    subtitle,
    actions: [],
  });
  header.appendChild(actions);

  const topHost = el("div", {});
  const albumsHost = el("div", {});
  const collectionsHost = el("div", {});
  const similarHost = el("div", {});

  const topSection = section(t("artist.topTracks"));
  topSection.appendChild(topHost);
  const albumsSection = section(t("artist.albums"));
  albumsSection.appendChild(albumsHost);
  // Collections shelf: albums the artist appears on without owning them.
  // Hidden until the reply arrives — an empty heading must not flash.
  const collectionsSection = section(t("artist.collections"));
  collectionsSection.appendChild(collectionsHost);
  collectionsSection.classList.add("hidden");
  const similarSection = section(t("artist.similar"));
  similarSection.appendChild(similarHost);

  const loading = loadingBlock();
  parts.scroll.append(header, loading, topSection, albumsSection, collectionsSection, similarSection);

  function actionButton(iconName: IconName, labelKey: string, primary: boolean, run: () => void): HTMLElement {
    const button = modalButton(t(labelKey), { primary, ghost: !primary });
    button.prepend(icon(iconName));
    button.addEventListener("click", run);
    return button;
  }

  actions.append(
    actionButton("play", "artist.play", true, () => {
      void playArtist(artist).catch((err) => toast(errorMessage(err), { error: true }));
    }),
    actionButton("radio", "artist.radio", false, () => {
      void radioFromArtist(artist);
    }),
    actionButton("heart", "artist.favorite", false, () => {
      void toggleFavoriteArtist(artist);
    }),
  );

  function renderTracks(tracks: Track[]): void {
    if (tracks.length === 0) {
      topHost.replaceChildren(el("p", { class: "section-sub muted", text: t("artist.noTracks") }));
      return;
    }
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    topHost.replaceChildren(
      simpleTrackList(tracks.slice(0, 10), {
        tracks: tracks.slice(0, 10),
        compact: true,
        onPlay: (index) => void playTracks(ids, index),
        onToggleLike: (track) => void toggleFavoriteTrack(track),
        contextTrack: (track) => trackMenuItems(track),
      }),
    );
  }

  function albumGrid(albums: AlbumRow[]): HTMLElement {
    return cardGrid(
      albums.map((album) =>
        albumCard(album, {
          onClick: () => navigate({ view: "album", artist: album.artist, album: album.album }),
          onPlay: () => void api.playAlbum(album.artist, album.album).catch((err) => toast(errorMessage(err), { error: true })),
        }),
      ),
    );
  }

  function renderAlbums(albums: AlbumRow[]): void {
    if (albums.length === 0) {
      albumsHost.replaceChildren(el("p", { class: "section-sub muted", text: t("artist.noAlbums") }));
      return;
    }
    albumsHost.replaceChildren(albumGrid(albums));
  }

  function renderCollections(albums: AlbumRow[]): void {
    if (albums.length === 0) {
      collectionsSection.classList.add("hidden");
      return;
    }
    collectionsSection.classList.remove("hidden");
    collectionsHost.replaceChildren(albumGrid(albums));
  }

  function renderSimilar(artists: ArtistRow[]): void {
    if (artists.length === 0) {
      similarHost.replaceChildren();
      similarSection.classList.add("hidden");
      return;
    }
    similarSection.classList.remove("hidden");
    similarHost.replaceChildren(
      cardGrid(
        artists.slice(0, 12).map((row) =>
          artistCard(row, {
            onClick: () => navigate({ view: "artist", artist: row.artist }),
          }),
        ),
      ),
    );
  }

  void (async () => {
    try {
      const [tracksReply, albumsReply] = await Promise.all([
        api.library({ artist, sort: "plays", limit: 10 }),
        api.albums({ artist, limit: 200 }),
      ]);
      if (disposed) return;
      const tracks = tracksReply.tracks ?? [];
      // Cover: the artist row if the server has one, else the first track.
      let coverPath: string | null = null;
      try {
        const artistsReply = await api.artists({ q: artist, limit: 5 });
        const row = (artistsReply.artists ?? []).find((candidate) => candidate.artist === artist);
        coverPath = row?.artwork ?? artworkPathForCoverId(row?.cover_track_id);
      } catch {
        // Fall through to the track-based cover.
      }
      if (!coverPath && tracks.length > 0) {
        const first = tracks[0];
        coverPath = first.artwork ?? artworkPathForCoverId(first.id ?? first.track_id);
      }
      if (disposed) return;
      coverSlot.replaceChildren(artworkImg({ path: coverPath, className: "cover-large round", icon: "user" }));
      renderTracks(tracks);
      renderAlbums(albumsReply.albums ?? []);
      loading.remove();

      // Header meta: «N треков · M альбомов» (web/mobile parity); the
      // collections count is appended once that shelf's reply arrives.
      const metaParts: string[] = [];
      if ((tracksReply.total ?? 0) > 0) metaParts.push(formatCount(tracksReply.total, "tracks"));
      if ((albumsReply.total ?? 0) > 0) metaParts.push(formatCount(albumsReply.total, "albums"));
      subtitle.textContent = metaParts.join(" · ");

      // Collections load independently — a failure only hides the shelf.
      try {
        const collectionsReply = await api.albums({ artist, kind: "collections", limit: 200 });
        if (!disposed) {
          renderCollections(collectionsReply.albums ?? []);
          if ((collectionsReply.total ?? 0) > 0) {
            subtitle.textContent += " · " + formatCount(collectionsReply.total, "collections");
          }
        }
      } catch {
        if (!disposed) renderCollections([]);
      }

      // Similar artists load independently — a failure only hides the shelf.
      try {
        const similar = await api.similarArtists(artist);
        if (!disposed) renderSimilar(similar.artists ?? []);
      } catch {
        if (!disposed) renderSimilar([]);
      }
      recallScroll(scrollKey, parts.scroll);
    } catch (err) {
      if (disposed) return;
      loading.remove();
      topHost.replaceChildren(emptyState(t("common.failed"), errorMessage(err), "alert"));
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
