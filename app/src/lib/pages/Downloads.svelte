<script lang="ts">
  import AddDownloadDialog from "../organisms/AddDownloadDialog.svelte";
  import DownloadList from "../organisms/DownloadList.svelte";
  import Toolbar from "../organisms/Toolbar.svelte";
  import { api } from "../api/client";
  import { ui } from "../stores/ui.svelte";

  // Cmd/Ctrl+V on the list (not in a field) opens the dialog with the pasted URL;
  // Cmd/Ctrl+N opens it empty.
  async function onkeydown(event: KeyboardEvent): Promise<void> {
    const target = event.target as HTMLElement;
    if (ui.addDialogOpen || target.closest("input, textarea, select")) return;
    if (!(event.metaKey || event.ctrlKey)) return;
    if (event.key === "n") {
      event.preventDefault();
      ui.openAddDialog();
    } else if (event.key === "v") {
      event.preventDefault();
      ui.openAddDialog((await api.readClipboard()).trim());
    }
  }
</script>

<svelte:window {onkeydown} />

<Toolbar />
<div class="list"><DownloadList /></div>
<AddDownloadDialog />

<style>
  .list {
    flex: 1;
    min-height: 0;
  }
</style>
