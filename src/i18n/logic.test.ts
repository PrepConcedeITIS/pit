// Pure-logic tests: i18n lookup/interpolation/plurals, error mapping and
// the format helpers. DOM components are intentionally not covered here
// (vitest runs in the node environment).

import { describe, expect, it } from "vitest";

import { errorKey, toAppError } from "../api";
import { formatCount, getLocale, setLocale, t } from "./index";
import {
  albumOwner,
  formatTime,
  greetingKey,
  playlistItemToTrack,
  primaryArtist,
  safePosition,
  splitArtists,
  trackArtist,
  trackArtists,
  trackKey,
  trackTitle,
} from "../lib/format";
import { createStore } from "../lib/store";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import { describeError, formatLogArgs, truncateLog } from "../lib/log-format";
import {
  LIBRARY_DEFAULT_SORT,
  LIBRARY_SORT_OPTIONS,
  LIBRARY_TABS,
  libraryRandomSeed,
} from "../lib/library";
import type { PlaylistItem, Track } from "../types";

describe("i18n", () => {
  it("translates known keys and falls back for unknown ones", () => {
    setLocale("en");
    expect(t("common.cancel")).toBe("Cancel");
    expect(t("no.such.key")).toBe("no.such.key");
  });

  it("interpolates {name} placeholders", () => {
    setLocale("en");
    expect(t("playlist.created", { name: "Rock" })).toContain("Rock");
    expect(t("search.empty", { query: "jazz" })).toContain("jazz");
    // Unknown placeholders are left intact.
    expect(t("playlist.created", {})).toContain("{name}");
  });

  it("switches to Russian and back", () => {
    setLocale("ru");
    expect(t("common.cancel")).toBe("Отмена");
    setLocale("en");
    expect(t("common.cancel")).toBe("Cancel");
  });

  it("formats counts with locale plurals", () => {
    setLocale("ru");
    expect(formatCount(1, "tracks")).toContain("трек");
    expect(formatCount(3, "tracks")).toMatch(/трека|треков/);
    expect(formatCount(0, "tracks")).toMatch(/треков/);
    expect(formatCount(2, "albums")).toMatch(/альбом/);
    setLocale("en");
    expect(formatCount(1, "tracks")).toBe("1 track");
    expect(formatCount(5, "tracks")).toBe("5 tracks");
  });

  it("ignores invalid locales", () => {
    const before = getLocale();
    setLocale("de" as "en");
    expect(getLocale()).toBe(before);
  });
});

describe("error mapping", () => {
  it("normalizes shaped and unshaped errors", () => {
    expect(toAppError({ code: "auth", message: "x", status: 401 })).toEqual({
      code: "auth",
      message: "x",
      status: 401,
    });
    const plain = toAppError("boom");
    expect(plain.code).toBe("unknown");
    expect(plain.message).toBe("boom");
  });

  it("maps codes to i18n keys", () => {
    setLocale("en");
    expect(errorKey({ code: "auth", message: "" })).toBe("error.auth");
    expect(errorKey({ code: "network", message: "" })).toBe("error.network");
    expect(errorKey({ code: "rate_limited", message: "" })).toBe("error.rateLimited");
    expect(errorKey({ message: "", status: 401 })).toBe("error.auth");
    expect(errorKey({ message: "server said no", code: "x" })).toBe("server said no");
    expect(errorKey({ message: "", code: "" })).toBe("error.generic");
  });
});

describe("format helpers", () => {
  const track: Track = {
    id: 7,
    artist: "  Artist A  ",
    artists: ["Parsed A", "Parsed B"],
    title: " Title T ",
    album: "Album",
    album_artist: "Various",
    duration: 205,
  };

  it("resolves track keys and titles", () => {
    expect(trackKey(track)).toBe(7);
    expect(trackKey({ track_id: 9 })).toBe(9);
    expect(trackKey({})).toBe(0);
    expect(trackTitle(track)).toBe("Title T");
    expect(trackTitle({})).toBe("—");
  });

  it("resolves artist/album owners", () => {
    // The API-parsed `artists` array wins over the raw credit (web rule).
    expect(primaryArtist(track)).toBe("Parsed A");
    expect(primaryArtist({ artist: "  Artist A  " })).toBe("Artist A");
    expect(primaryArtist({ artists: [" X ", " Y"] })).toBe("X");
    expect(primaryArtist({})).toBe("");
    expect(albumOwner(track)).toBe("Various");
    expect(albumOwner({ artist: "Solo" })).toBe("Solo");
  });

  it("splits raw artist credits with the web-player rules", () => {
    // Explicit separators split; "&" and Russian "и" do not.
    expect(splitArtists("Artist A / Artist B")).toEqual(["Artist A", "Artist B"]);
    expect(splitArtists("A; B")).toEqual(["A", "B"]);
    expect(splitArtists("A feat. B")).toEqual(["A", "B"]);
    // The feat./ft. marker must be space-separated on both sides.
    expect(splitArtists("A ft. B")).toEqual(["A", "B"]);
    expect(splitArtists("A ft.B")).toEqual(["A ft.B"]);
    expect(splitArtists("Simon & Garfunkel")).toEqual(["Simon & Garfunkel"]);
    expect(splitArtists("Король и Шут")).toEqual(["Король и Шут"]);
    expect(splitArtists("Fitz and The Tantrums")).toEqual(["Fitz and The Tantrums"]);
    // Case-insensitive dedupe keeps the first spelling.
    expect(splitArtists("A / a / B")).toEqual(["A", "B"]);
    expect(splitArtists("")).toEqual([]);
    expect(splitArtists("Solo")).toEqual(["Solo"]);
  });

  it("prefers the API artists array and falls back to splitting", () => {
    expect(trackArtists({ artists: [" X ", "", " Y "], artist: "raw" })).toEqual(["X", "Y"]);
    expect(trackArtists({ artist: "A / B" })).toEqual(["A", "B"]);
    expect(trackArtists({})).toEqual([]);
    // Primary artist is the first credit, not the whole raw string.
    expect(primaryArtist({ artist: "A / B feat. C" })).toBe("A");
    expect(trackArtist({ artist: "A / B" })).toBe("A, B");
    expect(trackArtist({})).toBe("—");
  });

  it("formats durations", () => {
    expect(formatTime(0)).toBe("0:00");
    expect(formatTime(65)).toBe("1:05");
    expect(formatTime(3725)).toBe("1:02:05");
  });

  it("maps playlist items to playable tracks", () => {
    const item: PlaylistItem = {
      item_id: "i1",
      track_id: 5,
      artist: "A",
      title: "T",
      album: "B",
      duration: 10,
    };
    const mapped = playlistItemToTrack(item);
    expect(mapped.id).toBe(5);
    expect(mapped.ready).toBe(true);
    const unresolved = playlistItemToTrack({
      item_id: "i2",
      track_id: 0,
      unresolved: true,
      unresolved_artist: "Ghost",
      unresolved_title: "Missing",
    });
    expect(unresolved.ready).toBe(false);
    expect(unresolved.artist).toBe("Ghost");
  });

  it("clamps playback positions", () => {
    expect(safePosition(-3, 100)).toBe(0);
    expect(safePosition(150, 100)).toBe(100);
    expect(safePosition(50, 0)).toBe(50);
  });

  it("picks greeting keys by hour", () => {
    expect(greetingKey(new Date(2026, 0, 1, 8))).toBe("home.greetingMorning");
    expect(greetingKey(new Date(2026, 0, 1, 14))).toBe("home.greetingDay");
    expect(greetingKey(new Date(2026, 0, 1, 22))).toBe("home.greetingEvening");
  });
});

describe("library browser options", () => {
  it("offers valid sort options and defaults per tab", () => {
    for (const tab of LIBRARY_TABS) {
      const values = LIBRARY_SORT_OPTIONS[tab].map((option) => option.value);
      expect(values).toContain(LIBRARY_DEFAULT_SORT[tab]);
      expect(values).toContain("random");
      expect(new Set(values).size).toBe(values.length);
    }
  });

  it("uses the web player's server sort keys", () => {
    expect(LIBRARY_SORT_OPTIONS.tracks.map((option) => option.value)).toEqual([
      "artist",
      "title",
      "album",
      "plays",
      "stale",
      "never",
      "random",
    ]);
    expect(LIBRARY_SORT_OPTIONS.artists.map((option) => option.value)).toEqual(["name", "tracks", "random"]);
    expect(LIBRARY_SORT_OPTIONS.albums.map((option) => option.value)).toEqual(["album", "artist", "tracks", "random"]);
  });

  it("draws a positive shuffle seed", () => {
    for (let i = 0; i < 20; i += 1) {
      const seed = libraryRandomSeed();
      expect(Number.isInteger(seed)).toBe(true);
      expect(seed).toBeGreaterThan(0);
      expect(seed).toBeLessThanOrEqual(2147483647);
    }
  });
});

describe("log formatting", () => {
  it("describes errors and arbitrary values without throwing", () => {
    const err = new Error("boom");
    expect(describeError(err)).toContain("boom");
    expect(describeError({ code: "network", message: "offline" })).toBe('{"code":"network","message":"offline"}');
    expect(describeError("plain")).toBe("plain");
    expect(describeError(null)).toBe("null");
    expect(describeError(10n)).toBe("10");
    const circular: Record<string, unknown> = {};
    circular.self = circular;
    expect(describeError(circular)).toContain("[Circular]");
    // BigInt inside an object must not make JSON.stringify throw.
    expect(describeError({ big: 5n })).toBe('{"big":"5n"}');
  });

  it("joins console arguments and truncates long messages", () => {
    expect(formatLogArgs(["failed", 42, { a: 1 }, undefined])).toBe('failed 42 {"a":1} undefined');
    expect(formatLogArgs([new Error("x")])).toContain("x");
    expect(truncateLog("abcdef", 4)).toBe("abc…");
    expect(truncateLog("abc", 4)).toBe("abc");
    expect(truncateLog("abcdef", 0)).toBe("");
  });
});

describe("store", () => {
  it("publishes patch updates and skips identical ones", () => {
    const store = createStore({ a: 1, b: 2 });
    let calls = 0;
    store.subscribe(() => {
      calls += 1;
    });
    store.set({ a: 1 });
    expect(calls).toBe(0);
    store.set({ a: 2 });
    expect(calls).toBe(1);
    expect(store.get()).toEqual({ a: 2, b: 2 });
  });
});

describe("scroll memory", () => {
  it("restores a remembered offset for the same key", () => {
    const source = { scrollTop: 640 };
    rememberScroll("test:restore", source as HTMLElement);
    const target = { scrollTop: 0 };
    recallScroll("test:restore", target as HTMLElement);
    expect(target.scrollTop).toBe(640);
  });

  it("forgets a key when the offset is zero", () => {
    const scroller = { scrollTop: 320 };
    rememberScroll("test:zero", scroller as HTMLElement);
    scroller.scrollTop = 0;
    rememberScroll("test:zero", scroller as HTMLElement);
    const target = { scrollTop: 0 };
    recallScroll("test:zero", target as HTMLElement);
    expect(target.scrollTop).toBe(0);
  });

  it("ignores unknown keys and missing scrollers", () => {
    const target = { scrollTop: 12 };
    recallScroll("test:unknown", target as HTMLElement);
    expect(target.scrollTop).toBe(12);
    expect(() => {
      rememberScroll("test:null", null);
      recallScroll("test:null", null);
      recallScroll("test:null", undefined);
    }).not.toThrow();
  });
});
