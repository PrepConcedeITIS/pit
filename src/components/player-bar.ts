// Bottom player bar: current track, transport controls, seek slider, volume
// and the radio proximity chips. Sliders are drag-safe: while the user holds
// a slider, incoming store events do not clobber the local value.

import { api, errorMessage } from "../api";
import { app, navigate, toggleQueue } from "../app-state";
import { t } from "../i18n";
import {
  albumOwner,
  clamp01,
  formatTime,
  primaryArtist,
  safePosition,
  trackArtists,
  trackKey,
  trackTitle,
} from "../lib/format";
import type { PlayerState } from "../types";
import { artworkImg } from "./artwork";
import { el, on } from "./dom";
import { icon } from "./icons";
import { toast } from "./toast";

export interface PlayerBarHandle {
  el: HTMLElement;
  update(state: PlayerState): void;
}

function setSliderFill(slider: HTMLInputElement, fraction: number): void {
  slider.style.setProperty("--fill", `${Math.round(clamp01(fraction) * 100)}%`);
}

export function createPlayerBar(): PlayerBarHandle {
  const bar = el("div", { class: "player-bar" });

  // ----- left: track info -----
  const artHost = el("div", {});
  const meta = el("div", { class: "player-meta" });
  const titleEl = el("div", { class: "player-title", text: t("player.noTrack") });
  const artistEl = el("div", { class: "player-artist" });
  const stationEl = el("div", { class: "player-station hidden" });
  meta.append(titleEl, artistEl, stationEl);

  // The click targets read the live track from this ref (set in renderTrack).
  let trackRef: PlayerState["current"] = null;
  titleEl.addEventListener("click", () => {
    const track = trackRef;
    const owner = track ? albumOwner(track) : "";
    if (track?.album && owner) navigate({ view: "album", artist: owner, album: track.album });
  });
  artistEl.addEventListener("click", () => {
    const artist = trackRef ? primaryArtist(trackRef) : "";
    if (artist) navigate({ view: "artist", artist });
  });

  const likeButton = el("button", { class: "icon-btn", type: "button", "aria-label": t("player.like"), title: t("player.like") });
  likeButton.appendChild(icon("heart"));
  likeButton.addEventListener("click", () => {
    api.playerLike().catch((err) => toast(errorMessage(err), { error: true }));
  });
  const likeRow = el("div", { class: "player-like-row" }, [likeButton]);

  const trackInfo = el("div", { class: "player-track" }, [artHost, meta, likeRow]);

  // ----- center: transport + progress -----
  const prevButton = el("button", { class: "ctrl-btn", type: "button", "aria-label": t("player.prev"), title: t("common.prev") });
  prevButton.appendChild(icon("skipBack"));
  prevButton.addEventListener("click", () => void api.playerPrevious().catch(noop));

  const playButton = el("button", { class: "play-btn", type: "button", "aria-label": t("player.play"), title: t("player.play") });
  playButton.appendChild(icon("play"));
  playButton.addEventListener("click", () => {
    const player = app.get().player;
    if (!player.current) {
      // Nothing loaded to toggle: start the "for you" station, like the web
      // player's play button does from an idle state.
      api.radioStart({}).catch((err) => toast(errorMessage(err), { error: true }));
      return;
    }
    void api.playerToggle().catch(noop);
  });

  const nextButton = el("button", { class: "ctrl-btn", type: "button", "aria-label": t("player.next"), title: t("common.next") });
  nextButton.appendChild(icon("skipForward"));
  nextButton.addEventListener("click", () => void api.playerNext().catch(noop));

  const timeLeft = el("span", { class: "time-label", text: "0:00" });
  const seekSlider = el("input", {
    class: "slider",
    type: "range",
    min: "0",
    max: "1000",
    value: "0",
    "aria-label": t("player.seek"),
  });
  const timeRight = el("span", { class: "time-label right", text: "0:00" });
  const progress = el("div", { class: "player-progress" }, [timeLeft, seekSlider, timeRight]);

  let seeking = false;
  let pendingSeek = 0;

  on(seekSlider, "input", () => {
    seeking = true;
    const max = Number(seekSlider.max) || 1000;
    pendingSeek = (Number(seekSlider.value) / max) * currentDuration;
    setSliderFill(seekSlider, Number(seekSlider.value) / max);
    timeLeft.textContent = formatTime(pendingSeek);
  });
  const commitSeek = (): void => {
    if (!seeking) return;
    seeking = false;
    const target = pendingSeek;
    api.playerSeek(target).catch((err) => toast(errorMessage(err), { error: true }));
  };
  on(seekSlider, "change", commitSeek);
  on(seekSlider, "blur", commitSeek);

  const center = el("div", { class: "player-center" }, [
    el("div", { class: "player-buttons" }, [prevButton, playButton, nextButton]),
    progress,
  ]);

  // ----- right: radio chips, volume, queue -----
  const closerChip = el("button", { class: "chip", type: "button", text: t("player.radioCloser") });
  closerChip.addEventListener("click", () => void tune("closer"));
  const widerChip = el("button", { class: "chip", type: "button", text: t("player.radioWider") });
  widerChip.addEventListener("click", () => void tune("wider"));
  const radioTune = el("div", { class: "radio-tune hidden" }, [closerChip, widerChip]);

  function tune(proximity: "closer" | "wider"): void {
    api.radioTune(proximity).catch((err) => toast(errorMessage(err), { error: true }));
  }

  const muteButton = el("button", { class: "ctrl-btn", type: "button", "aria-label": t("player.mute"), title: t("player.mute") });
  muteButton.appendChild(icon("volume"));
  muteButton.addEventListener("click", () => {
    api.playerMute().catch((err) => toast(errorMessage(err), { error: true }));
  });
  const volumeSlider = el("input", {
    class: "slider",
    type: "range",
    min: "0",
    max: "100",
    value: "80",
    "aria-label": t("player.volume"),
  });
  let volumeDragging = false;
  let volumeTimer = 0;
  let lastVolumeFlush = 0;
  let pendingVolume: number | null = null;
  // Leading-edge throttle: the first input of a drag flushes immediately and
  // later inputs flush at most every 30 ms, so the volume keeps up with a
  // *continuous* drag. (A trailing-only debounce would starve: input events
  // keep arriving every ~16 ms and the timer never fires until the drag
  // stops.) The Rust side debounces its own settings disk write; the final
  // value always commits on release.
  function flushVolume(): void {
    window.clearTimeout(volumeTimer);
    volumeTimer = 0;
    if (pendingVolume === null) return;
    const value = pendingVolume;
    pendingVolume = null;
    lastVolumeFlush = performance.now();
    api.playerVolume(value).catch(noop);
  }
  on(volumeSlider, "input", () => {
    volumeDragging = true;
    const value = Number(volumeSlider.value);
    setSliderFill(volumeSlider, value / 100);
    pendingVolume = value / 100;
    const wait = 30 - (performance.now() - lastVolumeFlush);
    if (wait <= 0) {
      flushVolume();
    } else if (!volumeTimer) {
      volumeTimer = window.setTimeout(flushVolume, wait);
    }
  });
  const commitVolume = (): void => {
    if (!volumeDragging) return;
    volumeDragging = false;
    flushVolume();
  };
  on(volumeSlider, "change", commitVolume);
  on(volumeSlider, "blur", commitVolume);

  const volumeWrap = el("div", { class: "volume-wrap" }, [muteButton, volumeSlider]);

  const queueButton = el("button", { class: "icon-btn", type: "button", "aria-label": t("player.queue"), title: t("nav.queue") });
  queueButton.appendChild(icon("list"));
  queueButton.addEventListener("click", () => toggleQueue());

  const right = el("div", { class: "player-right" }, [radioTune, volumeWrap, queueButton]);

  bar.append(trackInfo, center, right);

  // ----- update logic -----
  let currentDuration = 0;
  let lastArtKey = -2;
  let lastTitleKey = "";

  function renderTrack(state: PlayerState): void {
    const track = state.current;
    const key = track ? trackKey(track) : 0;
    const signature = `${key}:${state.stationName ?? ""}:${state.rating ?? ""}`;
    if (signature === lastTitleKey) return;
    lastTitleKey = signature;
    trackRef = track;

    if (!track) {
      lastArtKey = -2;
      const art = el("div", { class: "player-art" });
      art.appendChild(icon("music"));
      artHost.replaceChildren(art);
      titleEl.textContent = t("player.noTrack");
      titleEl.classList.remove("link");
      artistEl.textContent = "";
      artistEl.classList.remove("link");
      stationEl.classList.add("hidden");
      stationEl.textContent = "";
      return;
    }

    if (key !== lastArtKey) {
      lastArtKey = key;
      artHost.replaceChildren(artworkImg({ track, className: "player-art" }));
    }

    titleEl.textContent = trackTitle(track);
    // One link per credited artist (web-player parity); the container click
    // below remains the fallback for the primary artist.
    const artists = trackArtists(track);
    artistEl.replaceChildren();
    artists.forEach((name, i) => {
      if (i > 0) artistEl.appendChild(el("span", { class: "artist-sep", text: " · " }));
      const link = el("span", { class: "link", text: name });
      link.addEventListener("click", (event) => {
        event.stopPropagation();
        navigate({ view: "artist", artist: name });
      });
      artistEl.appendChild(link);
    });
    titleEl.classList.toggle("link", Boolean(track.album));
    artistEl.classList.toggle("link", artists.length > 0);

    const station = state.stationName ?? "";
    if (station) {
      stationEl.textContent = station;
      stationEl.classList.remove("hidden");
    } else {
      stationEl.classList.add("hidden");
    }
  }

  function renderControls(state: PlayerState): void {
    playButton.replaceChildren(icon(state.isPlaying ? "pause" : "play"));
    playButton.setAttribute("aria-label", state.isPlaying ? t("player.pause") : t("player.play"));
    // Only an in-flight operation disables the controls. `owned` is false
    // right after app start (no session claimed yet) but must NOT disable
    // play: with no track the button starts the "for you" station instead.
    const hasTrack = state.current !== null;
    prevButton.disabled = state.busy || !hasTrack;
    playButton.disabled = state.busy;
    nextButton.disabled = state.busy || !hasTrack;
  }

  function renderProgress(state: PlayerState): void {
    currentDuration = state.duration > 0 ? state.duration : 0;
    if (seeking) return;
    const position = safePosition(state.position, currentDuration);
    const fraction = currentDuration > 0 ? position / currentDuration : 0;
    seekSlider.value = String(Math.round(fraction * 1000));
    setSliderFill(seekSlider, fraction);
    timeLeft.textContent = formatTime(position);
    timeRight.textContent = currentDuration > 0 ? formatTime(currentDuration) : "0:00";
  }

  function renderVolume(state: PlayerState): void {
    if (volumeDragging) return;
    const volume = clamp01(state.volume);
    volumeSlider.value = String(Math.round(volume * 100));
    setSliderFill(volumeSlider, volume);
    muteButton.replaceChildren(icon(state.muted ? "volumeMute" : "volume"));
    muteButton.setAttribute("aria-label", state.muted ? t("player.unmute") : t("player.mute"));
    muteButton.classList.toggle("active", state.muted);
  }

  function renderLike(state: PlayerState): void {
    const rating = state.rating;
    likeButton.replaceChildren(icon("heart", { fill: rating === "like" }));
    likeButton.classList.toggle("liked", rating === "like");
    likeButton.classList.toggle("thumbed", rating === "dislike");
    likeButton.setAttribute("aria-label", rating === "like" ? t("track.unfavorite") : t("player.like"));
  }

  return {
    el: bar,
    update(state) {
      renderTrack(state);
      renderControls(state);
      renderProgress(state);
      renderVolume(state);
      renderLike(state);
      const radioOn = Boolean(state.anchor);
      bar.classList.toggle("radio-on", radioOn);
      radioTune.classList.toggle("hidden", !radioOn);
    },
  };
}

function noop(): void {
  // Transport errors surface via the player error banner already.
}
