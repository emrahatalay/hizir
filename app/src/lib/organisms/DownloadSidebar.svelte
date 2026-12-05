<script lang="ts">
  // IDM style tree under "Downloads": status sections, categories (built-in and the user's),
  // and queues. Each shows how many lines it holds.
  import { BUILT_IN } from "../domain/categories";
  import { t } from "../i18n/index.svelte";
  import { categories } from "../stores/categories.svelte";
  import { downloads, type Section } from "../stores/downloads.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";

  type Entry = { section: Section; label: string };

  const statuses = $derived<Entry[]>([
    { section: "all", label: t("section.all") },
    { section: "unfinished", label: t("section.unfinished") },
    { section: "finished", label: t("section.finished") },
  ]);
  const categoryEntries = $derived<Entry[]>([
    ...categories.custom.map((category) => ({
      section: `category:${category.id}`,
      label: category.name || category.id,
    })),
    ...BUILT_IN.map((category) => ({
      section: `category:${category.id}`,
      label: t(category.label),
    })),
  ]);
  const queueEntries = $derived<Entry[]>([
    { section: "queue:0", label: t("queue.main") },
    ...(settings.value?.queues ?? []).map((queue) => ({
      section: `queue:${queue.id}`,
      label: queue.name,
    })),
  ]);

  function choose(section: Section): void {
    downloads.section = section;
    downloads.selection = [];
    ui.page = "downloads";
  }
</script>

{#snippet group(title: string, entries: Entry[])}
  <div class="group" role="group" aria-label={title}>
    <span class="title">{title}</span>
    {#each entries as entry (entry.section)}
      {@const count = downloads.count(entry.section)}
      <button
        type="button"
        class:active={ui.page === "downloads" && downloads.section === entry.section}
        class:empty={count === 0}
        onclick={() => choose(entry.section)}
      >
        <span class="label">{entry.label}</span>
        {#if count > 0}<span class="count">{count}</span>{/if}
      </button>
    {/each}
  </div>
{/snippet}

<div class="tree">
  {@render group(t("section.status"), statuses)}
  {@render group(t("section.categories"), categoryEntries)}
  {@render group(t("section.queues"), queueEntries)}
</div>

<style>
  .tree {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
    overflow-y: auto;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .title {
    padding: 0 var(--space-2) var(--space-1);
    color: var(--color-text-subtle);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-height-sm);
    padding: 0 var(--space-2) 0 var(--space-4);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--color-text-muted);
    font: inherit;
    font-size: var(--text-sm);
    text-align: left;
    cursor: pointer;
  }
  button:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  button.active {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  .empty {
    color: var(--color-text-subtle);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }
</style>
