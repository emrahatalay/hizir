<script lang="ts">
  // IDM-style progress window of one download (or of a media download's parts together).
  // Detailed: tabs for status (Windows 11 style speed graph, facts and, on demand, the
  // connection bar and table), this download's speed limit and what to do when it is done.
  // Compact: name, percentage and a bar, like the collapsed Windows copy dialog.
  // Both choices are remembered for the next window.
  import { untrack } from "svelte";
  import Button from "../atoms/Button.svelte";
  import SpeedGraph from "../molecules/SpeedGraph.svelte";
  import SegmentBar from "../molecules/SegmentBar.svelte";
  import Tabs from "../molecules/Tabs.svelte";
  import ConnectionTable from "../organisms/ConnectionTable.svelte";
  import SpeedLimitPanel from "../organisms/SpeedLimitPanel.svelte";
  import AfterDonePanel from "../organisms/AfterDonePanel.svelte";
  import type { DownloadDetails } from "../api/bindings/DownloadDetails";
  import { SpeedHistory, type Point } from "../charts/speedHistory";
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

  const COMPACT_KEY = "hizir.progress.compact";
  const CONNECTIONS_KEY = "hizir.progress.connections";
  let compact = $state(localStorage.getItem(COMPACT_KEY) === "1");
  let showConnections = $state(localStorage.getItem(CONNECTIONS_KEY) === "1");
  type Tab = "status" | "limit" | "after";
  let tab: Tab = $state("status");
  $effect(() => {
    localStorage.setItem(COMPACT_KEY, compact ? "1" : "0");
    localStorage.setItem(CONNECTIONS_KEY, showConnections ? "1" : "0");
    const [width, height] = compact ? [440, 160] : showConnections ? [580, 760] : [580, 540];
    void api.resizeWindow(width, height);
  });

  // The part being downloaded now (media downloads fetch their tracks one after another).
  const detailId = $derived(
    ids.find((part) => downloads.rows[part]?.state === "running") ?? ids[0],
  );
  let details = $state<DownloadDetails | null>(null);
  $effect(() => {
    const target = detailId;
    let stopped = false;
    const poll = async () => {
      const next = await api.details(target).catch(() => null);
      if (!stopped) details = next;
    };
    void poll();
    const timer = setInterval(poll, 500);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  });

  /** IDM's "Status" line: what is happening right now. */
  const statusText = $derived.by(() => {
    if (!row) return "";
    if (row.state === "failed") return row.error ? errorMessage(row.error, t) : t("state.failed");
    if (row.state === "mergeFailed") return row.group?.mergeError ?? t("status.mergeFailed");
    if (row.state !== "running") return t(`status.${row.state}`);
    switch (details?.phase) {
      case "retrying":
        return t("status.retrying", { attempt: details.attempt, max: details.maxRetries });
      case "verifying":
        return t("status.verifying");
      case "receiving":
        return t("status.receiving");
      default:
        return t("status.connecting");
    }
  });

  // Not reactive itself: `points` is refreshed after each sample.
  const history = new SpeedHistory();
  let points: Point[] = $state([]);
  $effect(() => {
    if (row?.state !== "running") return;
    const known = row.size !== null && row.size > 0;
    history.add(known ? progressRatio(row.downloaded, row.size) : null, row.speed);
    untrack(() => (points = history.points()));
  });

  const ratio = $derived(
    !row
      ? 0
      : row.state === "completed" || row.state === "merging" || row.state === "mergeFailed"
        ? 1
        : progressRatio(row.downloaded, row.size),
  );
  const percent = $derived(Math.floor(ratio * 1000) / 10);
  const percentText = $derived(
    t("progress.percent", { percent: percent.toLocaleString(i18n.language) }),
  );
  const speedText = $derived(
    row?.state === "running" ? formatSpeed(row.speed, i18n.language) : "—",
  );
  const facts = $derived(
    row
      ? [
          { label: t("confirm.address"), value: row.url },
          { label: t("progress.status"), value: statusText, strong: true },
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
          ...(details?.speedLimit
            ? [
                {
                  label: t("limit.tab"),
                  value: formatSpeed(details.speedLimit, i18n.language),
                },
              ]
            : []),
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

<DialogLayout title={row?.fileName ?? t("progress.loading")} {compact}>
  {#if row}
    <div class="status">
      <StatusBadge state={row.state} />
      {#if row.size !== null}<span class="percent">{percentText}</span>{/if}
      {#if compact && row.state === "running"}
        <span class="quick">
          {speedText}{#if row.eta >= 0}<span class="muted eta">
              · {formatDuration(row.eta)}
            </span>{/if}
        </span>
      {/if}
    </div>
    {#if compact}
      <ProgressBar value={ratio} {tone} label={row.fileName ?? row.url} />
      <p class="line" title={statusText}>{statusText}</p>
    {:else}
      <Tabs
        bind:value={tab}
        label={t("progress.tabs")}
        options={[
          { value: "status", label: t("progress.tabStatus") },
          { value: "limit", label: t("limit.tab") },
          { value: "after", label: t("after.tab") },
        ]}
      />
      {#if tab === "status"}
        <SpeedGraph
          {points}
          progress={row.size !== null ? ratio : null}
          level={row.state === "running" ? history.level(row.speed) : 0}
          label={t("progress.speedLabel", { speed: speedText })}
        />
        <InfoGrid items={facts} />
        {#if showConnections}
          <div class="connections">
            <span class="caption">{t("progress.segments")}</span>
            <SegmentBar
              segments={details?.segments ?? []}
              size={details?.size ?? row.size}
              complete={row.state === "completed" || row.state === "merging"}
              label={t("progress.segments")}
            />
            <ConnectionTable
              connections={details?.connections ?? []}
              maxRetries={details?.maxRetries ?? 0}
            />
          </div>
        {/if}
      {:else if tab === "limit"}
        <SpeedLimitPanel {ids} current={details ? details.speedLimit : undefined} />
      {:else}
        <AfterDonePanel {ids} />
      {/if}
    {/if}
  {:else}
    <p class="muted">{t("progress.gone")}</p>
  {/if}

  {#snippet footer()}
    <button class="details" type="button" onclick={() => (compact = !compact)}>
      <span class="chevron" class:open={!compact}>›</span>
      {compact ? t("progress.more") : t("progress.less")}
    </button>
    {#if !compact && tab === "status"}
      <button class="details" type="button" onclick={() => (showConnections = !showConnections)}>
        {showConnections ? t("progress.hideConnections") : t("progress.showConnections")}
      </button>
    {/if}
    <span class="spacer"></span>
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
    {#if !compact}
      <Button variant="ghost" label={t("progress.close")} onclick={() => api.closeWindow()} />
    {/if}
  {/snippet}
</DialogLayout>

<style>
  .status {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    white-space: nowrap;
  }
  .percent {
    font-weight: var(--weight-medium);
    font-variant-numeric: tabular-nums;
  }
  .quick {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
  }
  .eta {
    margin-left: 0.35em;
  }
  .line {
    margin: 0;
    overflow: hidden;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .connections {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-2);
    min-height: 140px;
  }
  .caption {
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
  .muted {
    color: var(--color-text-muted);
  }
  .details {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-text-muted);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
  }
  .details:hover {
    color: var(--color-text);
  }
  .chevron {
    display: inline-block;
    transition: transform var(--duration-fast) var(--ease);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  .spacer {
    flex: 1;
  }
</style>
