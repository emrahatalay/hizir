<script lang="ts">
  import { formatDuration, formatSpeed } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";

  let { speed, eta }: { speed: number; eta: number } = $props();
</script>

<span class="speed">
  <span class="value">{formatSpeed(speed, i18n.language)}</span>
  {#if eta >= 0}<span class="eta">{t("row.eta", { time: formatDuration(eta) })}</span>{/if}
</span>

<style>
  .speed {
    display: inline-flex;
    gap: var(--space-2);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .value {
    color: var(--color-text);
    font-weight: var(--weight-medium);
  }
  .eta {
    color: var(--color-text-muted);
  }
</style>
