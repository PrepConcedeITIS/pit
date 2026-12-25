// "Add to playlist" picker: a modal with the existing playlists plus a
// "New playlist…" row that creates one inline and selects it.

import { api, errorMessage } from "../api";
import { t } from "../i18n";
import { app } from "../app-state";
import { el } from "./dom";
import { icon } from "./icons";
import { modalButton, openModal } from "./modal";
import { toast } from "./toast";

export type PlaylistPickerCallback = (playlistId: number, createdName: string | null) => void;

/**
 * Open the picker. `onPick` receives the playlist id (possibly just created)
 * and the name of a newly created playlist (or null when picking an existing
 * one). The callback runs after the modal closes.
 */
export function openPlaylistPicker(onPick: PlaylistPickerCallback): void {
  const playlists = app.get().playlists;
  const list = el("div", { class: "picker-list" });

  let selectedId: number | null = null;
  let createdName: string | null = null;
  const buttons: HTMLButtonElement[] = [];

  function select(id: number | null, button: HTMLButtonElement): void {
    selectedId = id;
    for (const other of buttons) other.classList.toggle("selected", other === button);
    confirmBtn.disabled = id === null;
  }

  for (const playlist of playlists) {
    const button = el("button", { class: "picker-item", type: "button" });
    button.appendChild(icon("list"));
    button.appendChild(el("span", { class: "picker-name", text: playlist.name }));
    const count = playlist.track_count ?? 0;
    if (count > 0) {
      button.appendChild(el("span", { class: "picker-meta", text: String(count) }));
    }
    button.addEventListener("click", () => select(playlist.id, button));
    buttons.push(button);
    list.appendChild(button);
  }

  // "New playlist…" row: click turns it into an inline text input.
  const newButton = el("button", { class: "picker-item create", type: "button" });
  newButton.appendChild(icon("plus"));
  newButton.appendChild(el("span", { text: t("playlist.newPlaylistOption") }));
  const input = el("input", {
    class: "input hidden",
    type: "text",
    placeholder: t("playlist.namePlaceholder"),
  });
  newButton.addEventListener("click", () => {
    if (!newButton.contains(input)) newButton.appendChild(input);
    input.classList.remove("hidden");
    window.setTimeout(() => input.focus(), 0);
  });
  list.appendChild(newButton);

  function submitNew(): void {
    const name = input.value.trim();
    if (!name) {
      toast(t("playlist.nameRequired"), { error: true });
      input.focus();
      return;
    }
    api
      .playlistCreate(name)
      .then((created) => {
        createdName = name;
        select(created.id, newButton);
      })
      .catch((err) => toast(errorMessage(err), { error: true }));
  }

  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submitNew();
    }
  });

  const confirmBtn = modalButton(t("common.add"), {
    primary: true,
    disabled: true,
    onClick: () => {
      if (selectedId === null) return;
      handle.close();
      onPick(selectedId, createdName);
    },
  });

  const handle = openModal({
    title: t("playlist.pickTitle"),
    body: list,
    foot: [modalButton(t("common.cancel"), { ghost: true, onClick: () => handle.close() }), confirmBtn],
  });
}
