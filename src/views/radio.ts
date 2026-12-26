// Radio: the "for you" hero station, the forgotten station, and favorite
// artists as radio anchors. The live station summary follows player state.

import { radioFromArtist, toggleFavoriteTrack, trackMenuItems, playTracks } from "../actions";
import { api, errorMessage } from "../api";
import { app } from "../app-state";
import { t } from "../i18n";
import { artistCard, loadingBlock, section } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { simpleTrackList } from "../components/track-list";
import { toast } from "../components/toast";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { ArtistRow, PlayerState, Track } from "../types";
import { page, type ViewHandle } from "./view";

export function createRadioView(): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = "radio";

  const hero = el("div", { class: "hero-card" });
  hero.appendChild(el("h2", { text: t("radio.forYou") }));
  hero.appendChild(el("p", { text: t("radio.forYouDesc") }));

  const startButton = el("button", { class: "btn primary", type: "button" });
  startButton.appendChild(icon("radio"));
  startButton.appendChild(el("span", { text: t("radio.start") }));
  startButton.addEventListener("click", () => {
    startButton.disabled = true;
    api
      .radioStart({})
      .then(() => toast(t("radio.started")))
      .catch((err) => toast(errorMessage(err), { error: true }))
      .finally(() => {
        startButton.disabled = false;
      });
  });

  const nowRow = el("div", { class: "radio-now hidden" });
  hero.append(startButton, nowRow);

  const stationSection = section(t("radio.currentStation"));
  const favoritesSection = section(t("radio.fromFavorites"), { sub: t("radio.fromFavoritesDesc") });
  const favoritesHost = el("div", {});
  favoritesSection.appendChild(favoritesHost);

  const forgottenSection = section(t("radio.forgotten"));
  const forgottenHost = el("div", {});
  forgottenSection.appendChild(forgottenHost);

  parts.scroll.append(hero, stationSection, favoritesSection, forgottenSection);

  // ----- live station summary (follows player state) -----
  function renderNow(state: PlayerState): void {
    const anchor = state.anchor;
    if (!anchor || state.mode !== "radio") {
      nowRow.classList.add("hidden");
      nowRow.replaceChildren();
      return;
    }
    const pills: HTMLElement[] = [];
    let text = "";
    if (anchor.kind === "track") text = t("radio.anchorTrack", { label: anchor.label ?? "" });
    else if (anchor.kind === "artist") text = t("radio.anchorArtist", { label: anchor.label ?? anchor.artist ?? "" });
    else if (anchor.kind === "album") text = t("radio.anchorAlbum", { label: anchor.label ?? anchor.album ?? "" });
    else text = t("radio.anchorForgotten");
    pills.push(el("span", { class: "pill-info", text }));
    if (anchor.proximity) {
      pills.push(el("span", { class: "pill-info", text: t(`radio.proximity.${anchor.proximity}`) }));
    }
    if (state.stationName) pills.push(el("span", { class: "pill-info", text: state.stationName }));
    nowRow.replaceChildren(...pills);
    nowRow.classList.remove("hidden");
  }
  renderNow(app.get().player);
  const unsubscribe = app.subscribe((state) => {
    if (!disposed) renderNow(state.player);
  });

  // ----- favorite artists as anchors -----
  function renderFavorites(artists: ArtistRow[]): void {
    if (disposed) return;
    if (artists.length === 0) {
      favoritesHost.replaceChildren(el("p", { class: "section-sub muted", text: t("radio.favoritesEmpty") }));
      return;
    }
    favoritesHost.replaceChildren(
      el(
        "div",
        { class: "card-grid" },
        artists.slice(0, 24).map((artist) =>
          artistCard(artist, {
            onClick: () => void radioFromArtist(artist.artist),
          }),
        ),
      ),
    );
  }

  // ----- forgotten station -----
  function renderForgotten(tracks: Track[]): void {
    if (disposed) return;
    if (tracks.length === 0) {
      forgottenHost.replaceChildren(el("p", { class: "section-sub muted", text: t("radio.forgottenEmpty") }));
      return;
    }
    const startForgotten = el("button", { class: "btn small", type: "button", text: t("radio.start") });
    startForgotten.addEventListener("click", () => {
      api
        .radioStart({ station: "forgotten" })
        .then(() => toast(t("radio.started")))
        .catch((err) => {
          if ((err as { code?: string })?.code === "conflict") {
            toast(t("radio.forgottenEmpty"), { error: true });
          } else {
            toast(errorMessage(err), { error: true });
          }
        });
    });
    const ids = tracks.map((track) => track.id ?? track.track_id ?? 0).filter((id) => id > 0);
    forgottenHost.replaceChildren(
      el("div", { class: "action-row" }, [startForgotten]),
      simpleTrackList(tracks.slice(0, 20), {
        tracks: tracks.slice(0, 20),
        compact: true,
        onPlay: (index) => void playTracks(ids, index),
        onToggleLike: (track) => void toggleFavoriteTrack(track),
        contextTrack: (track) => trackMenuItems(track),
      }),
    );
  }

  const loading = loadingBlock();
  parts.scroll.insertBefore(loading, stationSection);

  void (async () => {
    try {
      const favs = await api.favoritesList();
      renderFavorites(favs.artists ?? []);
    } catch {
      renderFavorites([]);
    }
    try {
      // Forgotten tracks: the library sort "stale" surfaces exactly those.
      const reply = await api.library({ sort: "stale", limit: 20 });
      renderForgotten(reply.tracks ?? []);
    } catch {
      renderForgotten([]);
    }
    loading.remove();
    recallScroll(scrollKey, parts.scroll);
  })();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      unsubscribe();
      rememberScroll(scrollKey, parts.scroll);
    },
  };
}
