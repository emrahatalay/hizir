// Navigation and dialog state.
import type { Item } from "./downloads.svelte";

export type Page = "downloads" | "scheduler" | "settings";
export type ListView = "table" | "cards";

class UiStore {
  page: Page = $state("downloads");
  addDialogOpen = $state(false);
  grabberOpen = $state(false);
  /** URL handed to the add dialog (e.g. pasted with Cmd+V on the list). */
  addDialogUrl = $state("");

  /** Lines waiting for the remove confirmation. */
  removeRequest: Item[] | null = $state(null);
  listView: ListView = $state(
    localStorage.getItem("hizir.listView") === "cards" ? "cards" : "table",
  );

  askRemove(items: Item[]): void {
    if (items.length > 0) this.removeRequest = items;
  }

  setListView(view: ListView): void {
    this.listView = view;
    localStorage.setItem("hizir.listView", view);
  }

  openAddDialog(url = ""): void {
    this.addDialogUrl = url;
    this.addDialogOpen = true;
  }
}

export const ui = new UiStore();
