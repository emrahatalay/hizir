<script lang="ts">
  // IDM style toolbar: large labelled buttons acting on the selection, plus search and the
  // table/card switch.
  import Icon, { type IconName } from "../atoms/Icon.svelte";
  import { t } from "../i18n/index.svelte";
  import { allowed, performOn, removeFinished, stopAll } from "../stores/bulk";
  import { downloads } from "../stores/downloads.svelte";
  import { ui } from "../stores/ui.svelte";

  type Tool = {
    icon: IconName;
    label: string;
    onclick: () => void;
    disabled?: boolean;
    primary?: boolean;
  };

  const selected = $derived(downloads.selectedItems);
  const anyActive = $derived(
    downloads.allItems.some((item) => ["running", "queued"].includes(downloads.itemState(item))),
  );
  const anyCompleted = $derived(
    downloads.allItems.some((item) => downloads.itemState(item) === "completed"),
  );

  const tools = $derived<Tool[]>([
    { icon: "plus", label: t("toolbar.add"), onclick: () => ui.openAddDialog(), primary: true },
    { icon: "globe", label: t("toolbar.grabber"), onclick: () => (ui.grabberOpen = true) },
    {
      icon: "play",
      label: t("toolbar.resume"),
      disabled: allowed(selected, "resume").length === 0,
      onclick: () => void performOn(selected, "resume"),
    },
    {
      icon: "pause",
      label: t("toolbar.stop"),
      disabled: allowed(selected, "pause").length === 0,
      onclick: () => void performOn(selected, "pause"),
    },
    {
      icon: "stop",
      label: t("toolbar.stopAll"),
      disabled: !anyActive,
      onclick: () => void stopAll(),
    },
    {
      icon: "trash",
      label: t("toolbar.remove"),
      disabled: selected.length === 0,
      onclick: () => ui.askRemove(selected),
    },
    {
      icon: "broom",
      label: t("toolbar.removeFinished"),
      disabled: !anyCompleted,
      onclick: removeFinished,
    },
    { icon: "clock", label: t("nav.scheduler"), onclick: () => (ui.page = "scheduler") },
    { icon: "settings", label: t("nav.settings"), onclick: () => (ui.page = "settings") },
  ]);
</script>

<header class="toolbar" data-tauri-drag-region>
  {#each tools as tool (tool.label)}
    <button
      type="button"
      class="tool"
      class:primary={tool.primary}
      disabled={tool.disabled}
      onclick={tool.onclick}
      title={tool.label}
    >
      <Icon name={tool.icon} size={20} />
      <span>{tool.label}</span>
    </button>
  {/each}
  <div class="spacer" data-tauri-drag-region></div>
  <label class="search">
    <Icon name="search" size={14} />
    <input
      type="search"
      bind:value={downloads.search}
      placeholder={t("toolbar.search")}
      aria-label={t("toolbar.search")}
      spellcheck={false}
    />
  </label>
  <div class="views" role="group" aria-label={t("toolbar.view")}>
    <button
      type="button"
      class:active={ui.listView === "table"}
      aria-pressed={ui.listView === "table"}
      title={t("toolbar.table")}
      onclick={() => ui.setListView("table")}
    >
      <Icon name="list" />
    </button>
    <button
      type="button"
      class:active={ui.listView === "cards"}
      aria-pressed={ui.listView === "cards"}
      title={t("toolbar.cards")}
      onclick={() => ui.setListView("cards")}
    >
      <Icon name="grid" />
    </button>
  </div>
</header>

<style>
  .toolbar {
    container-type: inline-size;
    display: flex;
    align-items: center;
    gap: 2px;
    height: 64px;
    padding: 0 var(--space-3);
    border-bottom: 1px solid var(--color-border);
    background: var(--color-surface);
  }
  .tool {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    min-width: 64px;
    height: 54px;
    padding: 0 var(--space-2);
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-xs);
    cursor: pointer;
  }
  /* Narrow windows: icons only (labels stay as tooltips). */
  @container (max-width: 860px) {
    .tool span {
      display: none;
    }
    .tool {
      min-width: 40px;
    }
    .search {
      width: 140px;
    }
  }
  .tool span {
    max-width: 104px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tool:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .tool:disabled {
    color: var(--color-text-subtle);
    cursor: default;
  }
  .tool.primary :global(svg) {
    color: var(--color-accent);
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
  .search {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    width: 200px;
    height: var(--control-height);
    padding: 0 var(--space-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg);
    color: var(--color-text-muted);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-sm);
    appearance: none;
  }
  /* The box shows the focus, not the field inside it (no ring within a ring). */
  .search input:focus-visible {
    box-shadow: none;
  }
  .search:focus-within {
    border-color: var(--color-accent);
    box-shadow: var(--focus-ring);
  }
  .views {
    display: flex;
    margin-left: var(--space-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .views button {
    display: grid;
    place-items: center;
    width: 32px;
    height: var(--control-height-sm);
    border: 0;
    background: none;
    color: var(--color-text-muted);
    cursor: pointer;
  }
  .views button.active {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
</style>
