// Playlist detail: header with actions, the playlist's track list with
// remove/reorder, and an "add tracks" library-search modal.

import {
  addTracksToPlaylist,
  deletePlaylist,
  duplicatePlaylist,
  playTracks,
  renamePlaylist,
  toggleFavoriteTrack,
  trackMenuItems,
} from "../actions";
import { api, errorMessage } from "../api";
import { loadPlaylists, navigate } from "../app-state";
import { t } from "../i18n";
import { artworkImg } from "../components/artwork";
import { emptyState, loadingBlock } from "../components/cards";
import { el } from "../components/dom";
import { icon, type IconName } from "../components/icons";
import { modalButton, openModal } from "../components/modal";
import { createTrackList, type TrackListHandle } from "../components/track-list";
import { playlistItemToTrack } from "../lib/format";
import { recallScroll, rememberScroll } from "../lib/scroll-memory";
import { toast } from "../components/toast";
import type { ContextItem, Playlist, PlaylistItem, TrackListOptions } from "../types";
import { page, pageHeader, type ViewHandle } from "./view";

const ADD_PAGE_SIZE = 30;

export function createPlaylistView(id: number): ViewHandle {
  const parts = page();
  let disposed = false;
  const scrollKey = `playlist:${id}`;
  // The offset is restored once after the first load; later mutations
  // (remove/move/rename/add) re-render without yanking the scroll position.
  let scrollRecallPending = true;

  const coverSlot = el("div", {});
  coverSlot.appendChild(artworkImg({ path: null, className: "cover-large", icon: "list" }));

  const eyebrow = el("div", { class: "eyebrow", text: t("playlist.playlist") });
  const title = el("h1", { class: "page-title", text: t("common.loading") });
  const subtitle = el("div", { class: "page-subtitle" });
  const actions = el("div", { class: "action-row" });
  const header = pageHeader({ cover: coverSlot, eyebrow: "", title: "", subtitle, actions: [] });
  header.querySelector(".eyebrow")?.replaceWith(eyebrow);
  header.querySelector(".page-title")?.replaceWith(title);
  header.appendChild(actions);

  const listHost = el("div", { class: "view" });
  listHost.appendChild(loadingBlock());
  parts.scroll.append(header, listHost);

  let playlist: Playlist | null = null;
  let items: PlaylistItem[] = [];
  const list: TrackListHandle = createTrackList();

  function isSmart(): boolean {
    return playlist?.type === "smart";
  }

  function trackOptions(): TrackListOptions {
    const tracks = items.map(playlistItemToTrack);
    const ids = tracks.map((track) => track.id ?? 0).filter((trackId) => trackId > 0);
    return {
      tracks,
      onPlay: (index) => void playTracks(ids, index),
      onToggleLike: (track) => void toggleFavoriteTrack(track),
      contextTrack: (track, index) => trackMenuItems(track, { leading: leadingItems(index) }),
      removeAction: isSmart() ? undefined : (_track, index) => void removeAt(index),
    };
  }

  function leadingItems(index: number): ContextItem[] {
    if (isSmart() || !playlist) return [];
    const item = items[index];
    if (!item) return [];
    const leading: ContextItem[] = [
      {
        label: t("playlist.removeTrack"),
        icon: "x",
        danger: true,
        action: () => void removeAt(index),
      },
    ];
    if (index > 0) {
      leading.push({
        label: t("playlist.moveUp"),
        icon: "arrowUp",
        action: () => void moveItem(index, index - 1),
      });
    }
    if (index < items.length - 1) {
      leading.push({
        label: t("playlist.moveDown"),
        icon: "arrowDown",
        action: () => void moveItem(index, index + 1),
      });
    }
    leading.push({ separator: true });
    return leading;
  }

  function refreshList(): void {
    if (disposed) return;
    if (items.length === 0) {
      listHost.replaceChildren(
        emptyState(t("playlist.empty"), isSmart() ? t("playlist.smartNote") : t("playlist.emptyHint"), "list"),
      );
      return;
    }
    listHost.replaceChildren(list.el);
    list.update(trackOptions());
  }

  async function reload(): Promise<void> {
    try {
      const next = await api.playlistGet(id);
      if (disposed) return;
      playlist = next;
      items = next.tracks ?? [];
      title.textContent = next.name;
      eyebrow.textContent =
        next.type === "smart" ? t("playlist.smart") : next.type === "mix" ? t("playlist.mix") : t("playlist.playlist");
      subtitle.textContent = next.description ?? "";
      const coverPath =
        next.cover_artwork ?? (next.cover_track_id ? `/api/artwork/${next.cover_track_id}` : null);
      coverSlot.replaceChildren(artworkImg({ path: coverPath, className: "cover-large", icon: "list" }));
      renderActions();
      refreshList();
      if (scrollRecallPending) {
        scrollRecallPending = false;
        recallScroll(scrollKey, parts.scroll);
      }
    } catch (err) {
      if (disposed) return;
      listHost.replaceChildren(emptyState(t("playlist.notFound"), errorMessage(err), "alert"));
    }
  }

  async function removeAt(index: number): Promise<void> {
    const item = items[index];
    if (!item || !playlist) return;
    try {
      await api.playlistRemoveTrack(playlist.id, item.item_id);
      await reload();
      await loadPlaylists();
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  }

  async function moveItem(from: number, to: number): Promise<void> {
    if (!playlist) return;
    const next = [...items];
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    try {
      await api.playlistReorder(
        playlist.id,
        next.map((item) => item.item_id),
      );
      await reload();
    } catch (err) {
      toast(errorMessage(err), { error: true });
    }
  }

  function actionButton(iconName: IconName, labelKey: string, primary: boolean, run: () => void): HTMLElement {
    const button = modalButton(t(labelKey), { primary, ghost: !primary });
    button.prepend(icon(iconName));
    button.addEventListener("click", run);
    return button;
  }

  function renderActions(): void {
    if (!playlist) return;
    const current = playlist;
    actions.replaceChildren();
    if (items.length > 0) {
      actions.appendChild(
        actionButton("play", "playlist.play", true, () => {
          void api.playlistPlay(current.id).catch((err) => toast(errorMessage(err), { error: true }));
        }),
      );
      actions.appendChild(
        actionButton("radio", "playlist.radio", false, () => {
          void api.playlistRadio(current.id).catch((err) => toast(errorMessage(err), { error: true }));
        }),
      );
    }
    if (!isSmart()) {
      actions.appendChild(
        actionButton("plus", "playlist.addTracks", false, () => openAddTracks(current)),
      );
      actions.appendChild(
        actionButton("edit", "common.edit", false, () => {
          void renamePlaylist(current.id, current.name, () => void reload());
        }),
      );
      actions.appendChild(
        actionButton("copy", "playlist.duplicate", false, () => {
          void duplicatePlaylist(current.id);
        }),
      );
      actions.appendChild(
        actionButton("trash", "common.delete", false, () => {
          void deletePlaylist(current.id, current.name, () => navigate({ view: "home" }));
        }),
      );
    }
  }

  // ----- add-tracks modal -----
  function openAddTracks(target: Playlist): void {
    const input = el("input", {
      class: "input",
      type: "text",
      placeholder: t("playlist.searchPlaceholder"),
    });
    const results = el("div", { class: "picker-list" });
    const checked = new Map<number, HTMLElement>();
    let debounce = 0;
    let generation = 0;

    const addBtn = modalButton(t("playlist.addSelected"), {
      primary: true,
      disabled: true,
      onClick: () => {
        const ids = [...checked.entries()]
          .filter(([, box]) => (box as HTMLInputElement).checked)
          .map(([trackId]) => trackId);
        handle.close();
        void addTracksToPlaylist(target.id, ids).then(() => {
          void reload();
          void loadPlaylists();
        });
      },
    });

    const handle = openModal({
      title: t("playlist.addTracksTitle", { name: target.name }),
      body: el("div", {}, [input, results]),
      foot: [modalButton(t("common.cancel"), { ghost: true, onClick: () => handle.close() }), addBtn],
      wide: true,
    });

    function syncAddButton(): void {
      addBtn.disabled = ![...checked.values()].some((box) => (box as HTMLInputElement).checked);
    }

    async function search(query: string): Promise<void> {
      const gen = ++generation;
      checked.clear();
      results.replaceChildren(loadingBlock());
      try {
        const reply = await api.library({ q: query, limit: ADD_PAGE_SIZE });
        if (disposed || gen !== generation) return;
        const tracks = reply.tracks ?? [];
        if (tracks.length === 0) {
          results.replaceChildren(el("p", { class: "muted", text: t("search.empty", { query: query || "…" }) }));
          return;
        }
        const fragment = document.createDocumentFragment();
        for (const track of tracks) {
          const trackId = track.id ?? track.track_id ?? 0;
          if (trackId <= 0) continue;
          const box = el("input", { type: "checkbox" }) as HTMLInputElement;
          box.addEventListener("change", syncAddButton);
          checked.set(trackId, box);
          const row = el("label", { class: "picker-item" }, [
            box,
            el("span", { class: "picker-name", text: track.title ?? "" }),
            el("span", { class: "picker-meta", text: track.artist ?? "" }),
          ]);
          fragment.appendChild(row);
        }
        results.replaceChildren(fragment);
      } catch {
        if (!disposed) results.replaceChildren(el("p", { class: "muted", text: t("common.failed") }));
      }
    }

    input.addEventListener("input", () => {
      window.clearTimeout(debounce);
      debounce = window.setTimeout(() => void search(input.value.trim()), 300);
    });
    void search("");
    window.setTimeout(() => input.focus(), 0);
  }

  void reload();

  return {
    el: parts.root,
    destroy() {
      disposed = true;
      rememberScroll(scrollKey, parts.scroll);
      list.destroy();
    },
  };
}
