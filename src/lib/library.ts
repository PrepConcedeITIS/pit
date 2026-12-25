// Shared library-browser constants: the three catalog sections, their
// server-side sort options and defaults (mirrors the web player's library
// tabs in player/internal/static/app.js).

import type { TranslationKey } from "../i18n";

export type LibraryTab = "tracks" | "artists" | "albums";

export interface LibrarySortOption {
  value: string;
  labelKey: TranslationKey;
}

export const LIBRARY_TABS: LibraryTab[] = ["tracks", "artists", "albums"];

export const LIBRARY_PAGE_SIZE = 100;

export const LIBRARY_SORT_OPTIONS: Record<LibraryTab, LibrarySortOption[]> = {
  tracks: [
    { value: "artist", labelKey: "library.sort.artist" },
    { value: "title", labelKey: "library.sort.title" },
    { value: "album", labelKey: "library.sort.album" },
    { value: "plays", labelKey: "library.sort.plays" },
    { value: "stale", labelKey: "library.sort.stale" },
    { value: "never", labelKey: "library.sort.never" },
    { value: "random", labelKey: "library.sort.random" },
  ],
  artists: [
    { value: "name", labelKey: "library.sort.name" },
    { value: "tracks", labelKey: "library.sort.tracks" },
    { value: "random", labelKey: "library.sort.random" },
  ],
  albums: [
    { value: "album", labelKey: "library.sort.album" },
    { value: "artist", labelKey: "library.sort.artist" },
    { value: "tracks", labelKey: "library.sort.tracks" },
    { value: "random", labelKey: "library.sort.random" },
  ],
};

export const LIBRARY_DEFAULT_SORT: Record<LibraryTab, string> = {
  tracks: "artist",
  artists: "name",
  albums: "album",
};

/** Seed for the server-side seeded shuffle ("random" sort). */
export function libraryRandomSeed(): number {
  return Math.floor(Math.random() * 2147483647) + 1;
}
