<script lang="ts">
  // IDM-style progress window of one download (or of a media download's parts together).
  import Button from "../atoms/Button.svelte";
  import ProgressBar from "../atoms/ProgressBar.svelte";
  import InfoGrid from "../molecules/InfoGrid.svelte";
  import StatusBadge from "../molecules/StatusBadge.svelte";
  import DialogLayout from "../templates/DialogLayout.svelte";
  import { api } from "../api/client";
  import { formatBytes, formatDuration, formatSpeed, progressRatio } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";
  import { errorMessage, perform } from "../stores/actions";
  import { aggregate, downloads, type DisplayRow } from "../stores/downloads.svelte";

  let { id }: { id: number } = $props();

  /** This download, or every part of its group added up. */
  const item = $derived(downloads.items.find((entry) => entry.ids.includes(id)));
  const row: DisplayRow | undefined = $derived.by(() => {
    const parts = (item?.ids ?? [id]).map((part) => downloads.rows[part]).filter(Boolean);
    if (parts.length === 0) return undefined;
    return parts.length === 1 && !parts[0].group ? parts[0] : aggregate(parts);
  });
  const ids = $derived(item?.ids ?? [id]);

  const ratio = $derived(
    !row
      ? 0
      : row.state === "completed" || row.state === "merging"
        ? 1
        : progressRatio(row.downloaded, row.size),
  );
  const percent = $derived(Math.floor(ratio * 1000) / 10);
  const facts = $derived(
    row
      ? [
          { label: t("confirm.address"), value: row.url },
          { label: t("progress.folder"), value: row.directory },
          {
            label: t("confirm.size"),
            value: row.size === null ? t("row.unknownSize") : formatBytes(row.size, i18n.language),
          },
          {
            label: t("progress.downloaded"),
            value: `${formatBytes(row.downloaded, i18n.language)}${row.size ? ` (${percent.toLocaleString(i18n.language)}%)` : ""}`,
            strong: true,
          },
          {
            label: t("progress.speed"),
            value: row.state === "running" ? formatSpeed(row.speed, i18n.language) : "—",
          },
          {
            label: t("progress.remaining"),
            value: row.state === "running" && row.eta >= 0 ? formatDuration(row.eta) : "—",
          },
          {
            label: t("progress.connections"),
            value: row.state === "running" ? String(row.connections) : "—",
          },
        ]
      : [],
  );
  const tone = $derived(
    row?.state === "completed"
      ? "success"
      : row?.state === "failed"
        ? "danger"
        : row?.state === "paused"
          ? "warning"
          : "accent",
  );
</script>

<DialogLayout title={row?.fileName ?? t("progress.loading")}>
  {#if row}
    <div class="status">
      <StatusBadge state={row.state} />
      {#if row.state === "failed" && row.error}
        <span class="error">{errorMessage(row.error, t)}</span>
      {/if}
    </div>
    <ProgressBar value={ratio} {tone} label={row.fileName ?? row.url} />
    <InfoGrid items={facts} />
  {:else}
    <p class="muted">{t("progress.gone")}</p>
  {/if}

  {#snippet footer()}
    {#if row?.state === "running" || row?.state === "queued"}
      <Button icon="pause" label={t("action.pause")} onclick={() => perform(row, "pause", ids)} />
      <Button
        variant="danger"
        icon="x"
        label={t("action.cancel")}
        onclick={() => perform(row, "cancel", ids)}
      />
    {:else if row?.state === "paused" || row?.state === "failed"}
      <Button icon="play" label={t("action.resume")} onclick={() => perform(row, "resume", ids)} />
      <Button
        variant="danger"
        icon="x"
        label={t("action.cancel")}
        onclick={() => perform(row, "cancel", ids)}
      />
    {:else if row?.state === "completed"}
      <Button icon="folder" label={t("action.reveal")} onclick={() => perform(row, "reveal")} />
      <Button
        variant="primary"
        icon="file"
        label={t("action.open")}
        onclick={() => perform(row, "open")}
      />
    {/if}
    <Button variant="ghost" label={t("progress.close")} onclick={() => api.closeWindow()} />
  {/snippet}
</DialogLayout>

<style>
  .status {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .error {
    color: var(--color-danger);
    font-size: var(--text-sm);
  }
  .muted {
    color: var(--color-text-muted);
  }
</style>
