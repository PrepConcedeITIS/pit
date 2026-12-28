// Locale runtime: translation lookup with `{param}` interpolation, plural
// counts via `Intl.PluralRules`, and a change notification for re-renders.
//
// `t()` never throws: an unknown key is returned as-is, which is also how raw
// server/Rust error messages (not i18n keys) pass through unchanged.

import type { Locale } from "../types";
import { en, type TranslationKey } from "./en";
import { ru } from "./ru";

export type { TranslationKey };

type Dict = Record<TranslationKey, string>;

const dicts: Record<Locale, Dict> = {
  en: en as Dict,
  ru,
};

const enDict = en as Dict;

export type PluralKind = "tracks" | "artists" | "albums" | "collections" | "plays";

type LocaleListener = (locale: Locale) => void;

const listeners = new Set<LocaleListener>();
const pluralRules = new Map<Locale, Intl.PluralRules>();

let current: Locale = "en";

export function getLocale(): Locale {
  return current;
}

export function setLocale(locale: Locale): void {
  if (locale === current || !(locale in dicts)) return;
  current = locale;
  for (const listener of [...listeners]) listener(locale);
}

/** Subscribe to locale changes; returns an unsubscribe function. */
export function onLocaleChange(listener: LocaleListener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function hasKey(key: string): key is TranslationKey {
  return key in enDict;
}

function rulesFor(locale: Locale): Intl.PluralRules {
  let rules = pluralRules.get(locale);
  if (!rules) {
    rules = new Intl.PluralRules(locale);
    pluralRules.set(locale, rules);
  }
  return rules;
}

/**
 * Translate `key` for the current locale. Missing keys fall back to English
 * and then to the raw key itself. `params` replace `{name}` placeholders.
 */
export function t(key: string, params?: Readonly<Record<string, string | number>>): string {
  let text = dicts[current][key as TranslationKey];
  if (text === undefined) text = enDict[key as TranslationKey];
  if (text === undefined) return key;
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined ? match : String(value);
  });
}

/** Localized count with proper Slavic/Germanic plurals ("3 трека" / "5 треков"). */
export function formatCount(count: number, kind: PluralKind): string {
  const safe = Number.isFinite(count) ? Math.round(count) : 0;
  const category = rulesFor(current).select(safe);
  const exact = `${kind}.${category}` as const;
  if (hasKey(exact)) return t(exact, { n: safe });
  return t(`${kind}.other`, { n: safe });
}