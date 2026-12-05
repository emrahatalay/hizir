<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./lib/api/client";
  import ConfirmDownload from "./lib/pages/ConfirmDownload.svelte";
  import DownloadProgress from "./lib/pages/DownloadProgress.svelte";
  import LinkPicker from "./lib/pages/LinkPicker.svelte";
  import Downloads from "./lib/pages/Downloads.svelte";
  import Scheduler from "./lib/pages/Scheduler.svelte";
  import Settings from "./lib/pages/Settings.svelte";
  import { currentRoute } from "./lib/route";
  import { categories } from "./lib/stores/categories.svelte";
  import { downloads } from "./lib/stores/downloads.svelte";
  import { settings } from "./lib/stores/settings.svelte";
  import { ui } from "./lib/stores/ui.svelte";
  import MainLayout from "./lib/templates/MainLayout.svelte";

  const route = currentRoute();

  onMount(() => {
    void settings.load();
    downloads.categorize = categories.of;
    // The information dialog and the link picker need no download list or live events.
    if (route.page === "confirm" || route.page === "links") return;
    const listeners = Promise.all([
      api.onProgress(downloads.onProgress),
      api.onLifecycle(downloads.onLifecycle),
    ]);
    void downloads.load();
    return () => void listeners.then((unlisten) => unlisten.forEach((stop) => stop()));
  });
</script>

{#if route.page === "confirm"}
  <ConfirmDownload offer={route.id} />
{:else if route.page === "links"}
  <LinkPicker offer={route.id} />
{:else if route.page === "progress"}
  <DownloadProgress id={route.id} />
{:else}
  <MainLayout>
    {#if ui.page === "downloads"}
      <Downloads />
    {:else if ui.page === "scheduler"}
      <Scheduler />
    {:else}
      <Settings />
    {/if}
  </MainLayout>
{/if}
