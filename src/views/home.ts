// Home: greeting, the "Made for you" mixes shelf and the "From your
// favorites" recommendation shelf.

import { playTracks, toggleFavoriteTrack, trackMenuItems } from "../actions";
import { api, errorMessage } from "../api";
import { navigate } from "../app-state";
import { t } from "../i18n";
import { greetingKey } from "../lib/format";
import { albumCard, cardGrid, cardRow, emptyState, loadingBlock, mixCard, section } from "../components/cards";
import { el } from "../components/dom";
import { simpleTrackList } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { AlbumRow, Mix, Track } from "../types";
import { page, type ViewHandle } from "./view";

const SHELF_LIMIT = 12;

export function createHomeView(): ViewHandle {
  const parts = page();
  const scope = el("div", {});
  parts.scroll.appendChild(scope);
  scope.appendChild(loadingBlock());

  let disposed = false;
  const scrollKey = "home";

  const refreshButton = el("button", { class: "btn small ghost", type: "button", text: t("home.mixesRefresh") });
  refreshButton.addEventListener("click", () => {
    api
      .mixPackEnqueue()
      .then(() => toast(t("home.mixesRefreshed")))
      .catch((err) => toast(errorMessage(err), { error: true }));
  });

  function trackShelf(tracks: Track[]): HTMLElement {
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    return simpleTrackList(tracks.slice(0, SHELF_LIMIT), {
      tracks: tracks.slice(0, SHELF_LIMIT),
      compact: true,
      onPlay: (index) => void playTracks(ids, index),
      onToggleLike: (track) => void toggleFavoriteTrack(track),
      contextTrack: (track) => trackMenuItems(track),
    });
  }

  function render(mixes: Mix[], recTracks: Track[], recAlbums: AlbumRow[]): void {
    if (disposed) return;
    scope.replaceChildren();

    scope.appendChild(
      el("div", { class: "view-header-row" }, [
        el("div", { class: "header-meta" }, [
          el("h1", { class: "page-title", text: t(greetingKey(new Date())) }),
        ]),
      ]),
    );

    // Mixes shelf. The seven weekday mixes ("weekday_*") get their own
    // section as a horizontal strip; everything else stays in the grid.
    const weekdayMixes = mixes.filter((mix) => mix.kind.startsWith("weekday_"));
    const otherMixes = mixes.filter((mix) => !mix.kind.startsWith("weekday_"));
    if (mixes.length === 0 || otherMixes.length > 0) {
      const mixesSection = section(t("home.mixes"), { action: refreshButton });
      if (mixes.length === 0) {
        mixesSection.appendChild(el("p", { class: "section-sub muted", text: t("home.mixesEmpty") }));
      } else {
        mixesSection.appendChild(
          cardGrid(
            otherMixes.map((mix) =>
              mixCard(mix, {
                onClick: () => navigate({ view: "mix", kind: mix.kind }),
                onPlay: () => void api.mixPlay(mix.kind).catch((err) => toast(errorMessage(err), { error: true })),
              }),
            ),
          ),
        );
      }
      scope.appendChild(mixesSection);
    }

    if (weekdayMixes.length > 0) {
      const weekdaySection = section(t("home.weekdayMixes"));
      weekdaySection.appendChild(
        cardRow(
          weekdayMixes.map((mix) =>
            mixCard(mix, {
              onClick: () => navigate({ view: "mix", kind: mix.kind }),
              onPlay: () => void api.mixPlay(mix.kind).catch((err) => toast(errorMessage(err), { error: true })),
            }),
          ),
        ),
      );
      scope.appendChild(weekdaySection);
    }

    // "From your favorites" shelves.
    if (recTracks.length > 0) {
      const showAll = el("button", { class: "btn small ghost", type: "button", text: t("home.showAll") });
      showAll.addEventListener("click", () => navigate({ view: "favorites" }));
      const recSection = section(t("home.recommended"), { action: showAll });
      recSection.appendChild(trackShelf(recTracks));
      scope.appendChild(recSection);
    }

    if (recAlbums.length > 0) {
      const albumSection = section(t("home.favorites"));
      albumSection.appendChild(
        cardGrid(
          recAlbums.slice(0, SHELF_LIMIT).map((album) =>
            albumCard(album, {
              onClick: () => navigate({ view: "album", artist: album.artist, album: album.album }),
              onPlay: () => void api.playAlbum(album.artist, album.album).catch((err) => toast(errorMessage(err), { error: true })),
            }),
          ),
        ),
      );
      scope.appendChild(albumSection);
    }

    if (recTracks.length === 0 && recAlbums.length === 0) {
      scope.appendChild(el("p", { class: "section-sub muted", text: t("home.recommendedEmpty") }));
    }
  }

  void (async () => {
    try {
      const [mixesReply, recs] = await Promise.all([api.mixes(), api.favoriteRecommendations()]);
      render(mixesReply.mixes ?? [], recs.tracks ?? [], recs.albums ?? []);
      recallScroll(scrollKey, parts.scroll);
    } catch (err) {
      if (disposed) return;
      scope.replaceChildren(emptyState(t("home.loadFailed"), errorMessage(err), "alert"));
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
