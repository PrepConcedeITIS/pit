// Listening history: 8 tabs — today and the six days before it, plus an
// arbitrary-date tab backed by the system date picker. The server speaks UTC
// RFC3339; day grouping and the HH:MM labels go through local Date getters
// only (see lib/history.ts). Tab switches inside the rolling window are
// served from cache; a date outside it fetches that single day.

import { playTracks } from "../actions";
import { api, errorMessage } from "../api";
import { formatCount, getLocale, t } from "../i18n";
import { emptyState, loadingBlock } from "../components/cards";
import { el } from "../components/dom";
import { icon } from "../components/icons";
import { formatDuration } from "../lib/format";
import {
  HISTORY_WINDOW_DAYS,
  dayBounds,
  dayKey,
  daysAgo,
  groupDayEvents,
  offsetDayKey,
  parseDayKey,
  startOfDay,
  type DayGroup,
  type HistoryRow,
} from "../lib/history";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import type { HistoryReply } from "../types";
import { page, type ViewHandle } from "./view";

/** Safety cap for one request; the server caps at 10000, the web UI uses 5000. */
const HISTORY_FETCH_LIMIT = 5000;

/** One fetch source (the rolling window or the custom day) with its own state. */
interface SourceState {
  reply: HistoryReply | null;
  loading: boolean;
  error: string | null;
  /** Bumped per request; stale responses are dropped by the comparison. */
  seq: number;
}

export function createHistoryView(): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = "history";

  // ----- state -----
  let offset = 0; // active tab: 0 = today … 6 = six days ago
  let customDay: string | null = null; // "YYYY-MM-DD" shown by the date tab
  const windowSource: SourceState = { reply: null, loading: true, error: null, seq: 0 };
  const customSource: SourceState = { reply: null, loading: false, error: null, seq: 0 };

  const locale = getLocale();
  const today = startOfDay(new Date());
  const windowStart = daysAgo(today, HISTORY_WINDOW_DAYS - 1);

  const tabFormatter = new Intl.DateTimeFormat(locale, { weekday: "short", day: "numeric", month: "short" });
  const headerFormatter = new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long" });
  const headerFormatterYear = new Intl.DateTimeFormat(locale, {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
  });
  const dateTabFormatter = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short" });
  const dateTabFormatterYear = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" });

  // ----- DOM -----
  const header = el("div", { class: "view-header-row" }, [
    el("div", { class: "header-meta" }, [
      el("div", { class: "eyebrow", text: t("nav.library") }),
      el("h1", { class: "page-title", text: t("history.title") }),
    ]),
  ]);

  const tabsBar = el("div", { class: "history-tabs", role: "tablist" });
  const tabButtons: HTMLButtonElement[] = [];
  for (let i = 0; i < HISTORY_WINDOW_DAYS; i += 1) {
    const button = el("button", { class: "history-tab", type: "button", role: "tab" });
    button.addEventListener("click", () => showOffset(i));
    tabButtons.push(button);
    tabsBar.appendChild(button);
  }
  const dateTab = el("button", { class: "history-tab", type: "button", role: "tab" });
  tabsBar.appendChild(dateTab);

  // Rendered but invisible: showPicker() needs a rendered element.
  const dateInput = el("input", { class: "history-date-input", type: "date" }) as HTMLInputElement;
  tabsBar.appendChild(dateInput);

  dateTab.addEventListener("click", () => {
    dateInput.value = customDay ?? dayKey(today);
    // showPicker must run inside the click gesture; focus is the fallback.
    const withPicker = dateInput as HTMLInputElement & { showPicker?: () => void };
    try {
      if (typeof withPicker.showPicker === "function") withPicker.showPicker();
      else dateInput.focus();
    } catch {
      dateInput.focus();
    }
  });
  dateInput.addEventListener("change", () => pickDate(dateInput.value));

  const notice = el("p", { class: "history-notice" });
  notice.hidden = true;

  const bodyHost = el("div", { class: "history-body" });
  parts.scroll.append(header, tabsBar, notice, bodyHost);

  // ----- fetching -----
  async function fetchRange(source: SourceState, from: string, to: string): Promise<void> {
    const seq = ++source.seq;
    source.loading = true;
    source.error = null;
    render();
    try {
      const reply = await api.history(from, to, HISTORY_FETCH_LIMIT);
      if (disposed || seq !== source.seq) return;
      source.reply = reply;
    } catch (err) {
      if (disposed || seq !== source.seq) return;
      source.error = errorMessage(err);
    } finally {
      if (!disposed && seq === source.seq) {
        source.loading = false;
        render();
      }
    }
  }

  async function loadWindow(): Promise<void> {
    const bounds = dayBounds(windowStart, HISTORY_WINDOW_DAYS);
    await fetchRange(windowSource, bounds.from, bounds.to);
    if (!disposed && windowSource.reply) recallScroll(scrollKey, parts.scroll);
  }

  function loadCustomDay(key: string): void {
    const day = parseDayKey(key);
    if (!day) return;
    const bounds = dayBounds(day, 1);
    void fetchRange(customSource, bounds.from, bounds.to);
  }

  // ----- navigation -----
  function showOffset(next: number): void {
    offset = next;
    customDay = null;
    render();
  }

  function pickDate(value: string): void {
    const picked = parseDayKey(value);
    if (!picked) return;
    const key = dayKey(picked);
    // Inside the cached rolling window: just switch to that offset tab.
    const startKey = dayKey(windowStart);
    const endKey = dayKey(today);
    if (key >= startKey && key <= endKey) {
      const diff = Math.round((today.getTime() - picked.getTime()) / 86400000);
      showOffset(Math.max(0, Math.min(HISTORY_WINDOW_DAYS - 1, diff)));
      return;
    }
    // Outside the window: fetch that single day.
    customDay = key;
    loadCustomDay(key);
  }

  // ----- rendering -----
  function render(): void {
    if (disposed) return;
    renderTabs();
    renderBody();
  }

  function renderTabs(): void {
    for (let i = 0; i < tabButtons.length; i += 1) {
      const button = tabButtons[i];
      button.textContent =
        i === 0 ? t("history.today") : i === 1 ? t("history.yesterday") : tabFormatter.format(daysAgo(today, i));
      const active = customDay === null && offset === i;
      button.classList.toggle("active", active);
      button.setAttribute("aria-selected", active ? "true" : "false");
    }
    const dateActive = customDay !== null;
    dateTab.classList.toggle("active", dateActive);
    dateTab.setAttribute("aria-selected", dateActive ? "true" : "false");
    const custom = dateActive ? parseDayKey(customDay as string) : null;
    dateTab.textContent = custom
      ? custom.getFullYear() === today.getFullYear()
        ? dateTabFormatter.format(custom)
        : dateTabFormatterYear.format(custom)
      : t("history.dateTab");
  }

  function renderBody(): void {
    if (disposed) return;
    const source = customDay !== null ? customSource : windowSource;
    const truncated = !source.loading && !source.error && source.reply ? Boolean(source.reply.truncated) : false;
    notice.hidden = !truncated;
    if (truncated) notice.textContent = t("history.truncated");

    if (source.loading) {
      bodyHost.replaceChildren(loadingBlock());
      return;
    }
    if (source.error) {
      const box = emptyState(t("common.failed"), source.error, "alert");
      const retryButton = el("button", { class: "btn", type: "button" }, [el("span", { text: t("common.retry") })]);
      retryButton.addEventListener("click", () => {
        if (customDay) loadCustomDay(customDay);
        else void loadWindow();
      });
      box.appendChild(retryButton);
      bodyHost.replaceChildren(box);
      return;
    }
    const reply = source.reply;
    if (!reply) {
      bodyHost.replaceChildren(loadingBlock());
      return;
    }
    const key = customDay ?? offsetDayKey(new Date(), offset);
    bodyHost.replaceChildren(renderDay(reply, key));
  }

  function renderDay(reply: HistoryReply, key: string): HTMLElement {
    const group = groupDayEvents(reply.events ?? [], key);
    const date = parseDayKey(key) ?? new Date();
    const head =
      date.getFullYear() === today.getFullYear() ? headerFormatter.format(date) : headerFormatterYear.format(date);
    const headRow = el("div", { class: "history-day-head-row" }, [el("h2", { class: "section-title", text: head })]);
    if (key === dayKey(today)) headRow.appendChild(el("span", { class: "history-chip", text: t("history.today") }));
    else if (key === dayKey(daysAgo(today, 1)))
      headRow.appendChild(el("span", { class: "history-chip", text: t("history.yesterday") }));
    const dayHead = el("div", { class: "history-day-head" }, [
      headRow,
      group.plays > 0 || group.listenedSec > 0 ? el("p", { class: "history-stats", text: statsLabel(group) }) : null,
    ]);
    if (group.rows.length === 0) {
      return el("section", { class: "history-day" }, [
        dayHead,
        emptyState(t("history.empty"), t("history.emptyHint"), "clock"),
      ]);
    }
    const list = el("ul", { class: "history-list" });
    for (const row of group.rows) list.appendChild(renderRow(group, row));
    return el("section", { class: "history-day" }, [dayHead, list]);
  }

  function statsLabel(group: DayGroup): string {
    const plays = formatCount(group.plays, "plays");
    return group.listenedSec > 0 ? `${plays} · ${formatDuration(group.listenedSec, locale)}` : plays;
  }

  function renderRow(group: DayGroup, row: HistoryRow): HTMLElement {
    const li = el("li", { class: "history-row" });
    li.appendChild(el("span", { class: "history-time", text: row.time }));
    const start = Math.max(0, group.order.indexOf(row.trackId));
    const trackButton = el("button", { class: "history-track", type: "button", "data-id": String(row.trackId) });
    trackButton.appendChild(el("span", { text: rowLabel(row) }));
    trackButton.addEventListener("click", () => void playTracks(group.order, start));
    li.appendChild(trackButton);
    const badges = el("span", { class: "history-badges" });
    if (group.liked.has(row.trackId)) {
      const heart = icon("heart", { fill: true, className: "like" });
      heart.setAttribute("aria-label", t("history.badgeLike"));
      badges.appendChild(heart);
    }
    if (group.skipped.has(row.trackId)) {
      const skip = icon("skipForward", { className: "skip" });
      skip.setAttribute("aria-label", t("history.badgeSkip"));
      badges.appendChild(skip);
    }
    if (badges.childNodes.length > 0) li.appendChild(badges);
    return li;
  }

  function rowLabel(row: HistoryRow): string {
    const artist = row.artist.trim();
    const title = row.title.trim();
    if (artist && title) return `${artist} — ${title}`;
    if (title) return title;
    return `#${row.trackId}`;
  }

  // ----- mount -----
  render();
  void loadWindow();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      rememberScroll(scrollKey, parts.scroll);
    },
  };
}
