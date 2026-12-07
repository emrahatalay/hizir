<script lang="ts">
  // Picks the window's page from its route. Pages are imported lazily, so a small dialog window
  // loads only its own page and not the main window with its download list.
  import { onMount } from "svelte";
  import { currentRoute } from "./lib/route";
  import { settings } from "./lib/stores/settings.svelte";

  const route = currentRoute();

  onMount(() => {
    void settings.load();
    // The information dialog and the link picker need no download list or live events.
    if (route.page === "confirm" || route.page === "links") return;
    let stop: (() => void) | undefined;
    let unmounted = false;
    void import("./lib/stores/live").then(({ startLive }) => {
      stop = startLive();
      if (unmounted) stop();
    });
    return () => {
      unmounted = true;
      stop?.();
    };
  });
</script>

{#if route.page === "confirm"}
  {#await import("./lib/pages/ConfirmDownload.svelte") then { default: Page }}
    <Page offer={route.id} />
  {/await}
{:else if route.page === "links"}
  {#await import("./lib/pages/LinkPicker.svelte") then { default: Page }}
    <Page offer={route.id} />
  {/await}
{:else if route.page === "progress"}
  {#await import("./lib/pages/DownloadProgress.svelte") then { default: Page }}
    <Page id={route.id} />
  {/await}
{:else}
  {#await import("./lib/pages/MainWindow.svelte") then { default: Page }}
    <Page />
  {/await}
{/if}
