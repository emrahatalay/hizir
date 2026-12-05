<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./lib/api/client";
  import Downloads from "./lib/pages/Downloads.svelte";
  import Settings from "./lib/pages/Settings.svelte";
  import { downloads } from "./lib/stores/downloads.svelte";
  import { settings } from "./lib/stores/settings.svelte";
  import { ui } from "./lib/stores/ui.svelte";
  import MainLayout from "./lib/templates/MainLayout.svelte";

  onMount(() => {
    const listeners = Promise.all([
      api.onProgress(downloads.onProgress),
      api.onLifecycle(downloads.onLifecycle),
    ]);
    void settings.load();
    void downloads.load();
    return () => void listeners.then((unlisten) => unlisten.forEach((stop) => stop()));
  });
</script>

<MainLayout>
  {#if ui.page === "downloads"}<Downloads />{:else}<Settings />{/if}
</MainLayout>
