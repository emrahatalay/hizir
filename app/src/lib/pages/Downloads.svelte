<script lang="ts">
  import AddDownloadDialog from "../organisms/AddDownloadDialog.svelte";
  import DownloadList from "../organisms/DownloadList.svelte";
  import DownloadTable from "../organisms/DownloadTable.svelte";
  import GrabberDialog from "../organisms/GrabberDialog.svelte";
  import RemoveDialog from "../organisms/RemoveDialog.svelte";
  import Toolbar from "../organisms/Toolbar.svelte";
  import { api } from "../api/client";
  import { performOn } from "../stores/bulk";
  import { downloads } from "../stores/downloads.svelte";
  import { ui } from "../stores/ui.svelte";

  let dragging = $state(false);

  // Shortcuts on the list (not in a field): Cmd/Ctrl+V adds the pasted URL, Cmd/Ctrl+N opens
  // the dialog empty, Cmd/Ctrl+A selects all, Delete/Backspace removes, Enter opens.
  async function onkeydown(event: KeyboardEvent): Promise<void> {
    const target = event.target as HTMLElement;
    if (
      ui.addDialogOpen ||
      ui.grabberOpen ||
      ui.removeRequest ||
      target.closest("input, textarea, select, dialog")
    )
      return;
    const command = event.metaKey || event.ctrlKey;
    if (command && event.key === "n") {
      event.preventDefault();
      ui.openAddDialog();
    } else if (command && event.key === "v") {
      event.preventDefault();
      ui.openAddDialog((await api.readClipboard()).trim());
    } else if (command && event.key === "a") {
      event.preventDefault();
      downloads.selectAll();
    } else if (event.key === "Delete" || (command && event.key === "Backspace")) {
      event.preventDefault();
      ui.askRemove(downloads.selectedItems);
    } else if (event.key === "Enter") {
      void performOn(downloads.selectedItems.slice(0, 1), "open");
    }
  }

  /** A link dragged from a browser or another app. */
  function droppedUrl(data: DataTransfer): string {
    const list = data.getData("text/uri-list");
    const text = list
      ? list.split(/\r?\n/).find((line) => line && !line.startsWith("#"))
      : data.getData("text/plain");
    return (text ?? "").trim();
  }

  function ondragover(event: DragEvent): void {
    const types = event.dataTransfer?.types ?? [];
    if (!types.includes("text/uri-list") && !types.includes("text/plain")) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
    dragging = true;
  }

  function ondrop(event: DragEvent): void {
    dragging = false;
    if (!event.dataTransfer) return;
    const url = droppedUrl(event.dataTransfer);
    if (!/^(https?|ftp):\/\//i.test(url)) return;
    event.preventDefault();
    ui.openAddDialog(url);
  }
</script>

<svelte:window {onkeydown} />

<Toolbar />
<div
  class="list"
  class:dragging
  role="region"
  {ondragover}
  ondragleave={() => (dragging = false)}
  {ondrop}
>
  {#if ui.listView === "table"}<DownloadTable />{:else}<DownloadList />{/if}
</div>
<AddDownloadDialog />
<RemoveDialog />
<GrabberDialog />

<style>
  .list {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .dragging::after {
    content: "";
    position: absolute;
    inset: 6px;
    border: 2px dashed var(--color-accent);
    border-radius: var(--radius-lg);
    background: var(--color-accent-soft);
    opacity: 0.5;
    pointer-events: none;
  }
</style>
