<script lang="ts">
  import Icon from "../atoms/Icon.svelte";
  import ProgressBar from "../atoms/ProgressBar.svelte";
  import DownloadActions from "../molecules/DownloadActions.svelte";
  import SpeedLabel from "../molecules/SpeedLabel.svelte";
  import StatusBadge from "../molecules/StatusBadge.svelte";
  import { formatBytes, progressRatio } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";
  import { api } from "../api/client";
  import { errorMessage, perform } from "../stores/actions";
  import type { DownloadId } from "../api/bindings/DownloadId";
  import type { DisplayRow } from "../stores/downloads.svelte";

  /** `ids`: the parts behind a grouped row; actions apply to all of them. */
  let { row, ids }: { row: DisplayRow; ids?: DownloadId[] } = $props();

  const tone = $derived(
    row.state === "completed"
      ? "success"
      : row.state === "failed" || row.state === "mergeFailed"
        ? "danger"
        : row.state === "paused"
          ? "warning"
          : row.state === "running" || row.state === "merging"
            ? "accent"
            : "muted",
  );
  const ratio = $derived(
    row.state === "completed" || row.state === "merging" || row.state === "mergeFailed"
      ? 1
      : progressRatio(row.downloaded, row.size),
  );
  const sizeText = $derived(
    row.size === null
      ? `${formatBytes(row.downloaded, i18n.language)} · ${t("row.unknownSize")}`
      : row.state === "completed" || row.state === "merging" || row.state === "mergeFailed"
        ? formatBytes(row.size, i18n.language)
        : `${formatBytes(row.downloaded, i18n.language)} / ${formatBytes(row.size, i18n.language)}`,
  );
</script>

<!-- Double-click opens the IDM-style progress window. -->
<div
  class="row"
  title={row.url}
  role="row"
  tabindex="-1"
  ondblclick={() => api.showProgress(ids?.[0] ?? row.id)}
>
  <div class="icon"><Icon name="file" size={18} /></div>
  <div class="main">
    <div class="top">
      <span class="name">{row.fileName ?? row.url}</span>
      <StatusBadge state={row.state} />
    </div>
    <ProgressBar value={ratio} {tone} label={row.fileName ?? row.url} />
    <div class="meta">
      <span class="size">{sizeText}</span>
      {#if row.state === "running"}
        <SpeedLabel speed={row.speed} eta={row.eta} />
        {#if row.connections > 0}
          <span class="muted">{t("row.connections", { count: row.connections })}</span>
        {/if}
      {:else if row.state === "failed" && row.error}
        <span class="error">{errorMessage(row.error, t)}</span>
      {:else if row.state === "mergeFailed" && row.group?.mergeError}
        <span class="error">{row.group.mergeError}</span>
      {/if}
    </div>
  </div>
  <DownloadActions state={row.state} onaction={(action) => perform(row, action, ids)} />
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-bottom: 1px solid var(--color-border);
    background: var(--color-surface);
    contain: layout paint;
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  .icon {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-md);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--weight-medium);
  }
  .meta {
    display: flex;
    gap: var(--space-3);
    font-size: var(--text-sm);
    color: var(--color-text-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
  }
  .muted {
    color: var(--color-text-subtle);
  }
  .error {
    color: var(--color-danger);
  }
</style>
