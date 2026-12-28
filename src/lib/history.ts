// Pure helpers for the listening-history view: local-day arithmetic and the
// UTC range math behind GET /api/history. No DOM and no i18n here — the view
// formats labels; this file only computes days, bounds and the day grouping
// (same rules as the web player's history block in app.js).

import type { HistoryEvent } from "../types";

/** Today plus the six days before it. */
export const HISTORY_WINDOW_DAYS = 7;

/** Actions that count as a play — one row per event, repeats stay repeated. */
export const HISTORY_START_ACTIONS: ReadonlySet<string> = new Set(["track_start", "start"]);

/** Actions that contribute listened seconds; "skip" also marks the track. */
export const HISTORY_END_ACTIONS: ReadonlySet<string> = new Set(["track_end", "finish", "skip"]);

/** Local calendar day as "YYYY-MM-DD" (local getters only, never UTC). */
export function dayKey(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

/** Parse "YYYY-MM-DD" into a LOCAL Date; rejects calendar rollovers (Feb 30). */
export function parseDayKey(value: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(value ?? "").trim());
  if (!m) return null;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  // Reject dates the calendar rolled over (e.g. February 30).
  if (d.getFullYear() !== Number(m[1]) || d.getMonth() !== Number(m[2]) - 1 || d.getDate() !== Number(m[3])) return null;
  return d;
}

/** Midnight of `date`'s local day. */
export function startOfDay(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

/** `days` whole days before `now`'s local day, at midnight. */
export function daysAgo(now: Date, days: number): Date {
  const d = startOfDay(now);
  d.setDate(d.getDate() - days);
  return d;
}

/** Day key of the day `offset` days before `now` (0 = today). */
export function offsetDayKey(now: Date, offset: number): string {
  return dayKey(daysAgo(now, offset));
}

/**
 * Query bounds as UTC RFC3339 instants of local midnights covering `days`
 * days starting at `startDay`. The anchor is local noon — adding whole days
 * to it never crosses a DST shift.
 */
export function dayBounds(startDay: Date, days: number): { from: string; to: string } {
  const anchor = new Date(startDay.getFullYear(), startDay.getMonth(), startDay.getDate(), 12, 0, 0, 0);
  const from = new Date(anchor);
  from.setHours(0, 0, 0, 0);
  const to = new Date(anchor);
  to.setDate(to.getDate() + days);
  to.setHours(0, 0, 0, 0);
  return { from: from.toISOString(), to: to.toISOString() };
}

export interface HistoryRow {
  trackId: number;
  /** Local "HH:MM" of the play. */
  time: string;
  title: string;
  artist: string;
}

export interface DayGroup {
  plays: number;
  listenedSec: number;
  /** One row per play event, chronological (the server sorts newest-first). */
  rows: HistoryRow[];
  /** Unique track ids in first-seen order — the day's play-queue order. */
  order: number[];
  liked: Set<number>;
  skipped: Set<number>;
}

function localTimeLabel(date: Date): string {
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

/**
 * Group one day's events. `ts` (UTC) is converted through local Date getters;
 * events outside `key` are dropped. "progress" heartbeats are ignored, the
 * same track played several times stays several rows, and like/skip badges
 * are collected per track for the whole day.
 */
export function groupDayEvents(events: HistoryEvent[], key: string): DayGroup {
  const ordered = [...events].sort(
    (a, b) => String(a.ts || "").localeCompare(String(b.ts || "")) || (Number(a.id) || 0) - (Number(b.id) || 0),
  );
  const group: DayGroup = {
    plays: 0,
    listenedSec: 0,
    rows: [],
    order: [],
    liked: new Set(),
    skipped: new Set(),
  };
  const seen = new Set<number>();
  for (const ev of ordered) {
    const when = new Date(ev.ts);
    if (!Number.isFinite(when.getTime())) continue;
    if (dayKey(when) !== key) continue;
    const action = String(ev.action || "");
    if (HISTORY_START_ACTIONS.has(action)) group.plays += 1;
    if (HISTORY_END_ACTIONS.has(action)) group.listenedSec += Math.max(0, Number(ev.listened_sec) || 0);
    const trackId = Number(ev.track_id);
    if (Number.isFinite(trackId) && trackId > 0) {
      if (HISTORY_START_ACTIONS.has(action)) {
        group.rows.push({ trackId, time: localTimeLabel(when), title: ev.title || "", artist: ev.artist || "" });
        if (!seen.has(trackId)) {
          seen.add(trackId);
          group.order.push(trackId);
        }
      }
      if (action === "like") group.liked.add(trackId);
      if (action === "skip") group.skipped.add(trackId);
    }
  }
  return group;
}
