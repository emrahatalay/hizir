<script lang="ts">
  import Button from "../atoms/Button.svelte";
  import SegmentedControl from "../molecules/SegmentedControl.svelte";
  import { api } from "../api/client";
  import { t } from "../i18n/index.svelte";
  import { downloads, type Filter } from "../stores/downloads.svelte";
  import { ui } from "../stores/ui.svelte";

  const filters = $derived<{ value: Filter; label: string }[]>([
    { value: "all", label: t("filter.all") },
    { value: "active", label: t("filter.active") },
    { value: "finished", label: t("filter.finished") },
  ]);

  async function pauseAll(): Promise<void> {
    const ids = downloads.ids.filter((id) =>
      ["running", "queued"].includes(downloads.rows[id].state),
    );
    await Promise.allSettled(ids.map((id) => api.pause(id)));
  }

  async function resumeAll(): Promise<void> {
    const ids = downloads.ids.filter((id) =>
      ["paused", "failed"].includes(downloads.rows[id].state),
    );
    await Promise.allSettled(ids.map((id) => api.resume(id)));
  }
</script>

<header class="toolbar" data-tauri-drag-region>
  <Button
    variant="primary"
    icon="plus"
    label={t("toolbar.add")}
    onclick={() => ui.openAddDialog()}
  />
  <Button variant="ghost" iconOnly icon="play" label={t("toolbar.resumeAll")} onclick={resumeAll} />
  <Button variant="ghost" iconOnly icon="pause" label={t("toolbar.pauseAll")} onclick={pauseAll} />
  <div class="spacer" data-tauri-drag-region></div>
  <SegmentedControl bind:value={downloads.filter} options={filters} label={t("nav.downloads")} />
</header>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 52px;
    padding: 0 var(--space-4);
    border-bottom: 1px solid var(--color-border);
    background: var(--color-surface);
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
</style>
