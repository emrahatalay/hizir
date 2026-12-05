<script lang="ts">
  // Per connection rows of the progress window: number, bytes received, what it is doing.
  import type { ConnectionView } from "../api/bindings/ConnectionView";
  import { formatBytes } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";

  let { connections, maxRetries }: { connections: ConnectionView[]; maxRetries: number } = $props();

  function info(connection: ConnectionView): string {
    switch (connection.state) {
      case "receiving":
        return t("connection.receiving");
      case "retrying":
        return t("connection.retrying", { attempt: connection.attempt, max: maxRetries });
      default:
        return t("connection.connecting");
    }
  }
</script>

<div class="table" role="region" aria-label={t("progress.connectionsTable")}>
  <table>
    <thead>
      <tr>
        <th class="number">{t("connection.number")}</th>
        <th class="bytes">{t("progress.downloaded")}</th>
        <th>{t("connection.info")}</th>
      </tr>
    </thead>
    <tbody>
      {#each connections as connection (connection.number)}
        <tr class={connection.state}>
          <td class="number">{connection.number}</td>
          <td class="bytes">{formatBytes(connection.downloaded, i18n.language)}</td>
          <td>{info(connection)}</td>
        </tr>
      {:else}
        <tr><td colspan="3" class="empty">{t("connection.none")}</td></tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .table {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
  }
  th {
    position: sticky;
    top: 0;
    padding: var(--space-1) var(--space-2);
    background: var(--color-surface-raised);
    color: var(--color-text-muted);
    font-weight: var(--weight-medium);
    text-align: left;
  }
  td {
    padding: 2px var(--space-2);
    border-top: 1px solid var(--color-border);
  }
  .number {
    width: 3em;
  }
  .bytes {
    width: 9em;
  }
  .retrying td {
    color: var(--color-warning);
  }
  .connecting td {
    color: var(--color-text-muted);
  }
  .empty {
    color: var(--color-text-subtle);
  }
</style>
