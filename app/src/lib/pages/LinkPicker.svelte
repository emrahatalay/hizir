<script lang="ts">
  // IDM's "download all": the links of a page (or of the selection) with check boxes, filters
  // by file type and text, then one click adds the chosen ones.
  import { onMount } from "svelte";
  import Button from "../atoms/Button.svelte";
  import Select from "../atoms/Select.svelte";
  import Toggle from "../atoms/Toggle.svelte";
  import DialogLayout from "../templates/DialogLayout.svelte";
  import { api, type LinkOffer } from "../api/client";
  import { BUILT_IN } from "../domain/categories";
  import { fileNameOf, hostOf, looksLikePage } from "../domain/links";
  import { t } from "../i18n/index.svelte";
  import { queueOptions } from "../stores/bulk";
  import { categories } from "../stores/categories.svelte";
  import { settings } from "../stores/settings.svelte";

  let { offer }: { offer: number } = $props();

  type Row = {
    index: number;
    url: string;
    text: string;
    name: string;
    host: string;
    category: string;
    page: boolean;
  };

  let data = $state<LinkOffer | null>(null);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state("");
  let search = $state("");
  let kind = $state("all");
  let showPages = $state(false);
  let chosen = $state<number[]>([]);
  let directory = $state<string | null>(null);
  let queue = $state("0");
  let startPaused = $state(false);

  onMount(async () => {
    data = await api.getLinks(offer);
    loading = false;
    if (!data) error = t("links.gone");
    // Files are chosen at the start; pages only when asked for.
    chosen = rows.filter((row) => !row.page).map((row) => row.index);
  });

  const rows = $derived<Row[]>(
    (data?.links ?? []).map((link, index) => {
      const name = fileNameOf(link.url);
      return {
        index,
        url: link.url,
        text: link.text,
        name,
        host: hostOf(link.url),
        category: categories.of(name, link.url),
        page: looksLikePage(link.url),
      };
    }),
  );
  const kinds = $derived.by(() => {
    const files = rows.filter((row) => showPages || !row.page);
    const labelOf = (id: string) =>
      categories.find(id)?.name ??
      t(BUILT_IN.find((entry) => entry.id === id)?.label ?? "category.other");
    const ids = [...new Set(files.map((row) => row.category))];
    return [
      { value: "all", label: `${t("section.all")} (${files.length})` },
      ...ids.map((id) => ({
        value: id,
        label: `${labelOf(id)} (${files.filter((row) => row.category === id).length})`,
      })),
    ];
  });
  const visible = $derived.by(() => {
    const needle = search.trim().toLowerCase();
    return rows.filter(
      (row) =>
        (showPages || !row.page) &&
        (kind === "all" || row.category === kind) &&
        (!needle ||
          row.url.toLowerCase().includes(needle) ||
          row.text.toLowerCase().includes(needle)),
    );
  });
  const chosenVisible = $derived(visible.filter((row) => chosen.includes(row.index)));
  const queues = $derived(settings.value ? queueOptions() : []);

  function toggle(index: number): void {
    chosen = chosen.includes(index)
      ? chosen.filter((other) => other !== index)
      : [...chosen, index];
  }

  function selectVisible(on: boolean): void {
    const ids = new Set(visible.map((row) => row.index));
    chosen = on ? [...new Set([...chosen, ...ids])] : chosen.filter((index) => !ids.has(index));
  }

  async function chooseFolder(): Promise<void> {
    directory = (await api.pickFolder()) ?? directory;
  }

  async function accept(): Promise<void> {
    if (busy || chosenVisible.length === 0) return;
    busy = true;
    try {
      await api.acceptLinks(
        offer,
        chosenVisible.map((row) => row.index),
        directory,
        Number(queue),
        startPaused,
      );
    } catch (failure) {
      error = String(failure);
      busy = false;
    }
  }
</script>

<DialogLayout title={data ? t("links.title", { page: data.title }) : t("links.loading")}>
  {#if data}
    <div class="filters">
      <input
        class="search"
        type="search"
        bind:value={search}
        placeholder={t("links.search")}
        aria-label={t("links.search")}
        spellcheck={false}
      />
      <Select bind:value={kind} options={kinds} label={t("links.kind")} />
      <Toggle bind:checked={showPages} label={t("links.showPages")} />
    </div>
    <div class="bar">
      <span>{t("links.count", { chosen: chosenVisible.length, total: visible.length })}</span>
      <span class="spacer"></span>
      <button type="button" class="link" onclick={() => selectVisible(true)}>
        {t("links.selectAll")}
      </button>
      <button type="button" class="link" onclick={() => selectVisible(false)}>
        {t("links.selectNone")}
      </button>
    </div>
    <ul class="list" aria-label={t("links.list")}>
      {#each visible as row (row.index)}
        <li>
          <label title={row.url}>
            <input
              type="checkbox"
              checked={chosen.includes(row.index)}
              onchange={() => toggle(row.index)}
            />
            <span class="name">{row.name}</span>
            <span class="text">{row.text}</span>
            <span class="host">{row.host}</span>
          </label>
        </li>
      {:else}
        <li class="empty">{t("links.none")}</li>
      {/each}
    </ul>
    <div class="options">
      <span class="path" title={directory ?? ""}>{directory ?? t("add.defaultFolder")}</span>
      <Button icon="folder" label={t("add.choose")} onclick={chooseFolder} />
      {#if queues.length > 1}
        <Select bind:value={queue} options={queues} label={t("queue.label")} />
      {/if}
      <Toggle bind:checked={startPaused} label={t("add.startPaused")} />
    </div>
  {:else if !loading}
    <p class="error">{error}</p>
  {/if}
  {#if data && error}<p class="error">{error}</p>{/if}

  {#snippet footer()}
    <Button variant="ghost" label={t("add.cancel")} onclick={() => api.closeWindow()} />
    <Button
      variant="primary"
      icon="download"
      label={t("links.download", { count: chosenVisible.length })}
      disabled={busy || chosenVisible.length === 0}
      onclick={accept}
    />
  {/snippet}
</DialogLayout>

<style>
  .filters,
  .options,
  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .search {
    flex: 1;
    height: 32px;
    padding: 0 var(--space-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg);
    color: var(--color-text);
    font: inherit;
  }
  .search:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .bar {
    color: var(--color-text-muted);
    font-size: var(--text-sm);
  }
  .spacer {
    flex: 1;
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-accent);
    font: inherit;
    cursor: pointer;
  }
  .list {
    flex: 1;
    min-height: 120px;
    margin: 0;
    padding: 0;
    overflow: auto;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg);
    list-style: none;
    font-size: var(--text-sm);
  }
  li {
    border-bottom: 1px solid var(--color-border);
    content-visibility: auto;
    contain-intrinsic-size: auto 28px;
  }
  label {
    display: grid;
    grid-template-columns: auto minmax(0, 2fr) minmax(0, 2fr) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-2);
    height: 32px;
    padding: 0 var(--space-2);
    cursor: pointer;
  }
  label:hover {
    background: var(--color-surface-hover);
  }
  .name,
  .text,
  .host {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .text,
  .host {
    color: var(--color-text-muted);
  }
  .empty {
    padding: var(--space-4);
    color: var(--color-text-subtle);
    text-align: center;
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--color-text-muted);
    font-size: var(--text-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .error {
    margin: 0;
    color: var(--color-danger);
  }
</style>
