// Pure-logic tests for the listening-history helpers (local-day arithmetic,
// UTC bounds, day grouping). Vitest runs in the node environment — no DOM.

import { describe, expect, it } from "vitest";

import {
  HISTORY_WINDOW_DAYS,
  dayBounds,
  dayKey,
  daysAgo,
  groupDayEvents,
  offsetDayKey,
  parseDayKey,
  startOfDay,
} from "./history";
import type { HistoryEvent } from "../types";

function event(overrides: Partial<HistoryEvent> & { ts: string; action: string }): HistoryEvent {
  return {
    id: 1,
    track_id: 11,
    title: "Song",
    artist: "Artist",
    album: "Album",
    ...overrides,
  };
}

describe("day keys", () => {
  it("formats local days zero-padded", () => {
    expect(dayKey(new Date(2026, 11, 28))).toBe("2026-12-28");
    expect(dayKey(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
  });

  it("parses keys back into local dates", () => {
    const parsed = parseDayKey("2026-12-21");
    expect(parsed).not.toBeNull();
    expect(dayKey(parsed as Date)).toBe("2026-12-21");
  });

  it("rejects garbage and calendar rollovers", () => {
    expect(parseDayKey("2026-02-30")).toBeNull();
    expect(parseDayKey("2026-13-01")).toBeNull();
    expect(parseDayKey("21.12.2026")).toBeNull();
    expect(parseDayKey("")).toBeNull();
    expect(parseDayKey(" 2026-12-21 ")).not.toBeNull();
  });

  it("computes offsets from a fixed now", () => {
    const now = new Date(2026, 11, 28, 15, 0);
    expect(offsetDayKey(now, 0)).toBe("2026-12-28");
    expect(offsetDayKey(now, 1)).toBe("2026-12-27");
    expect(offsetDayKey(now, 6)).toBe("2026-12-22");
    // Across a month boundary.
    expect(offsetDayKey(new Date(2026, 11, 3), 5)).toBe("2026-11-28");
  });

  it("starts days at local midnight and steps whole days", () => {
    const now = new Date(2026, 11, 28, 23, 59, 59);
    expect(startOfDay(now).getHours()).toBe(0);
    const week = daysAgo(now, HISTORY_WINDOW_DAYS - 1);
    expect(dayKey(week)).toBe("2026-12-22");
    expect(week.getHours()).toBe(0);
  });
});

describe("dayBounds", () => {
  it("covers local midnights as UTC instants", () => {
    const bounds = dayBounds(new Date(2026, 11, 22), 7);
    expect(bounds.from).toBe(new Date(2026, 11, 22, 0, 0, 0, 0).toISOString());
    expect(bounds.to).toBe(new Date(2026, 11, 29, 0, 0, 0, 0).toISOString());
  });

  it("spans a single day", () => {
    const bounds = dayBounds(new Date(2026, 0, 1), 1);
    expect(bounds.from).toBe(new Date(2026, 0, 1, 0, 0, 0, 0).toISOString());
    expect(bounds.to).toBe(new Date(2026, 0, 2, 0, 0, 0, 0).toISOString());
  });

  it("crosses month boundaries without gaps", () => {
    // Nov 29 + 5 days = Dec 4 (November has 30 days).
    const bounds = dayBounds(new Date(2026, 10, 29), 5);
    expect(bounds.from).toBe(new Date(2026, 10, 29, 0, 0, 0, 0).toISOString());
    expect(bounds.to).toBe(new Date(2026, 11, 4, 0, 0, 0, 0).toISOString());
  });
});

describe("groupDayEvents", () => {
  const day = "2026-12-27";
  // Local instants of 2026-12-27 — the UTC strings shift with the machine TZ,
  // the grouping must not.
  const at = (hours: number, minutes: number): string =>
    new Date(2026, 11, 27, hours, minutes, 0, 0).toISOString();

  it("keeps one row per play, including repeats of the same track", () => {
    const group = groupDayEvents(
      [
        event({ id: 3, ts: at(11, 30), track_id: 22, action: "track_start" }),
        event({ id: 2, ts: at(11, 0), track_id: 11, action: "track_start" }),
        event({ id: 1, ts: at(10, 0), track_id: 11, action: "start" }),
      ],
      day,
    );
    expect(group.plays).toBe(3);
    expect(group.rows).toHaveLength(3);
    // Chronological regardless of the server's newest-first order.
    expect(group.rows.map((row) => row.time)).toEqual(["10:00", "11:00", "11:30"]);
    // The queue order dedupes repeats, first-seen first.
    expect(group.order).toEqual([11, 22]);
  });

  it("sums listened seconds from end actions only", () => {
    const group = groupDayEvents(
      [
        event({ id: 1, ts: at(10, 0), action: "track_end", listened_sec: 200 }),
        event({ id: 2, ts: at(10, 5), action: "finish", listened_sec: 100 }),
        event({ id: 3, ts: at(10, 9), action: "skip", listened_sec: 30 }),
        event({ id: 4, ts: at(10, 12), action: "track_start", listened_sec: 999 }),
      ],
      day,
    );
    expect(group.listenedSec).toBe(330);
    expect(group.plays).toBe(1);
  });

  it("collects like/skip badges per track for the whole day", () => {
    const group = groupDayEvents(
      [
        event({ id: 1, ts: at(9, 0), track_id: 5, action: "track_start" }),
        event({ id: 2, ts: at(9, 30), track_id: 5, action: "like" }),
        event({ id: 3, ts: at(10, 0), track_id: 6, action: "track_start" }),
        event({ id: 4, ts: at(10, 30), track_id: 6, action: "skip" }),
      ],
      day,
    );
    expect(group.liked.has(5)).toBe(true);
    expect(group.skipped.has(6)).toBe(true);
    expect(group.skipped.has(5)).toBe(false);
  });

  it("drops other days, invalid timestamps and progress heartbeats", () => {
    const group = groupDayEvents(
      [
        event({ id: 1, ts: at(10, 0), action: "track_start" }),
        event({ id: 2, ts: new Date(2026, 11, 26, 23, 0).toISOString(), action: "track_start" }),
        event({ id: 3, ts: new Date(2026, 11, 28, 0, 0).toISOString(), action: "track_start" }),
        event({ id: 4, ts: "not-a-date", action: "track_start" }),
        event({ id: 5, ts: at(10, 1), action: "progress", position_sec: 42 }),
      ],
      day,
    );
    expect(group.plays).toBe(1);
    expect(group.rows).toHaveLength(1);
    expect(group.listenedSec).toBe(0);
  });

  it("handles an empty event list", () => {
    const group = groupDayEvents([], day);
    expect(group.plays).toBe(0);
    expect(group.rows).toHaveLength(0);
    expect(group.order).toEqual([]);
  });
});
