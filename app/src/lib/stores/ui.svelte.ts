// Navigation and dialog state.
export type Page = "downloads" | "settings";

class UiStore {
  page: Page = $state("downloads");
  addDialogOpen = $state(false);
  /** URL handed to the add dialog (e.g. pasted with Cmd+V on the list). */
  addDialogUrl = $state("");

  openAddDialog(url = ""): void {
    this.addDialogUrl = url;
    this.addDialogOpen = true;
  }
}

export const ui = new UiStore();
