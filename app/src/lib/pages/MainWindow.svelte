<script lang="ts">
  // The main window: its layout and the page picked in the sidebar.
  import Downloads from "./Downloads.svelte";
  import Scheduler from "./Scheduler.svelte";
  import Settings from "./Settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import MainLayout from "../templates/MainLayout.svelte";
</script>

<MainLayout>
  {#if ui.page === "downloads"}
    <Downloads />
  {:else if ui.page === "scheduler"}
    <Scheduler />
  {:else}
    <Settings />
  {/if}
</MainLayout>
