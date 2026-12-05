<script lang="ts">
  // Virtualized: only the rows in view (plus a small overscan) exist in the DOM, so 1000+
  // downloads scroll as smoothly as ten.
  import DownloadRow from "./DownloadRow.svelte";
  import Icon from "../atoms/Icon.svelte";
  import { t } from "../i18n/index.svelte";
  import { aggregate, downloads } from "../stores/downloads.svelte";

  const ROW_HEIGHT = 64;
  const OVERSCAN = 6;

  let scrollTop = $state(0);
  let viewport = $state(0);

  const items = $derived(downloads.items);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const last = $derived(
    Math.min(items.length, Math.ceil((scrollTop + viewport) / ROW_HEIGHT) + OVERSCAN),
  );
  const slice = $derived(items.slice(first, last));

  function onscroll(event: Event): void {
    const element = event.currentTarget as HTMLElement;
    scrollTop = element.scrollTop;
    if (element.scrollHeight - element.scrollTop - element.clientHeight < ROW_HEIGHT * 10) {
      void downloads.loadMoreFinished();
    }
  }
</script>

{#if items.length === 0}
  <div class="empty">
    <div class="badge"><Icon name="download" size={28} /></div>
    <h2>{t("empty.title")}</h2>
    <p>{t("empty.body")}</p>
  </div>
{:else}
  <div class="viewport" bind:clientHeight={viewport} {onscroll}>
    <div class="spacer" style:height="{items.length * ROW_HEIGHT}px">
      <div class="window" style:transform="translateY({first * ROW_HEIGHT}px)">
        {#each slice as item (item.key)}
          {@const parts = item.ids.map((id) => downloads.rows[id]).filter(Boolean)}
          {#if parts.length === 1 && !parts[0].group}
            <DownloadRow row={parts[0]} />
          {:else if parts.length > 0}
            <DownloadRow row={aggregate(parts)} ids={item.ids} />
          {/if}
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .viewport {
    height: 100%;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .spacer {
    position: relative;
  }
  .window {
    position: absolute;
    /* Not promoted to its own layer: a full-width retina layer of the visible rows costs tens
       of MB of GPU memory, and scrolling is already composited by the viewport. */
    inset: 0 0 auto 0;
  }
  .empty {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    color: var(--color-text-muted);
    text-align: center;
  }
  .badge {
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    margin-bottom: var(--space-2);
    border-radius: var(--radius-lg);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
    color: var(--color-text);
  }
  p {
    margin: 0;
  }
</style>
