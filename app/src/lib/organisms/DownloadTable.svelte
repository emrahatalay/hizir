<script lang="ts">
  // IDM style table: sortable, resizable columns the user can show or hide (right click on
  // the header). Virtualized like the card list. Click selects, Cmd/Ctrl and Shift extend,
  // double click opens the progress window, right click opens the action menu.
  import Icon from "../atoms/Icon.svelte";
  import ContextMenu, { type MenuItem } from "../molecules/ContextMenu.svelte";
  import StatusBadge from "../molecules/StatusBadge.svelte";
  import { api, joinPath } from "../api/client";
  import { dragIcon } from "../domain/dragIcon";
  import { BUILT_IN } from "../domain/categories";
  import {
    formatBytes,
    formatDate,
    formatDuration,
    formatSpeed,
    progressRatio,
  } from "../format/format";
  import { i18n, t } from "../i18n/index.svelte";
  import { errorMessage } from "../stores/actions";
  import { rowMenu } from "../stores/bulk";
  import { columns, type Column, type ColumnId } from "../stores/columns.svelte";
  import {
    downloads,
    isFinished,
    type DisplayRow,
    type Item,
    type SortColumn,
  } from "../stores/downloads.svelte";
  import { categories } from "../stores/categories.svelte";

  const ROW_HEIGHT = 34;
  const OVERSCAN = 10;

  let scrollTop = $state(0);
  let viewport = $state(0);
  let menu: { x: number; y: number; items: MenuItem[] } | null = $state(null);

  const items = $derived(downloads.items);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const last = $derived(
    Math.min(items.length, Math.ceil((scrollTop + viewport) / ROW_HEIGHT) + OVERSCAN),
  );
  const slice = $derived(items.slice(first, last));

  function onscroll(event: Event): void {
    const element = event.currentTarget as HTMLElement;
    scrollTop = element.scrollTop;
    if (element.scrollHeight - element.scrollTop - element.clientHeight < ROW_HEIGHT * 20) {
      void downloads.loadMoreFinished();
    }
  }

  function onrowclick(event: MouseEvent, item: Item): void {
    const mode = event.shiftKey ? "range" : event.metaKey || event.ctrlKey ? "toggle" : "only";
    downloads.select(item.key, mode);
  }

  function onrowmenu(event: MouseEvent, item: Item): void {
    event.preventDefault();
    if (!downloads.isSelected(item.key)) downloads.select(item.key);
    menu = { x: event.clientX, y: event.clientY, items: rowMenu(downloads.selectedItems) };
  }

  /** Finished files of the selection leave the window as real files (Finder, mail...). */
  function ondragstart(event: DragEvent, item: Item): void {
    event.preventDefault();
    if (!downloads.isSelected(item.key)) downloads.select(item.key);
    const paths = downloads.selectedItems
      .filter((entry) => downloads.itemState(entry) === "completed")
      .map((entry) => downloads.display(entry))
      .filter((row) => row?.fileName)
      .map((row) => joinPath(row!.directory, row!.fileName!));
    if (paths.length > 0) void api.dragFiles(paths, dragIcon(paths.length));
  }

  function onheadermenu(event: MouseEvent): void {
    event.preventDefault();
    menu = {
      x: event.clientX,
      y: event.clientY,
      items: [
        ...columns.all.map((column): MenuItem => ({
          kind: "check",
          label: t(column.label),
          checked: column.visible,
          disabled: column.id === "name",
          onselect: () => columns.toggle(column.id),
        })),
        { kind: "separator" },
        { label: t("column.reset"), onselect: () => columns.reset() },
      ],
    };
  }

  /** Drag on a header edge to resize its column. */
  function startResize(event: PointerEvent, column: Column): void {
    event.preventDefault();
    event.stopPropagation();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const startX = event.clientX;
    const startWidth = column.width;
    const move = (next: PointerEvent) =>
      columns.resize(column.id, startWidth + next.clientX - startX);
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  }

  const categoryLabel = (name: string, url: string): string => {
    const id = downloads.categorize(name, url);
    const builtIn = BUILT_IN.find((category) => category.id === id);
    return builtIn ? t(builtIn.label) : (categories.find(id)?.name ?? id);
  };

  function text(row: DisplayRow, id: ColumnId): string {
    const running = row.state === "running";
    switch (id) {
      case "size":
        return row.size === null ? t("row.unknownSize") : formatBytes(row.size, i18n.language);
      case "speed":
        return running ? formatSpeed(row.speed, i18n.language) : "";
      case "eta":
        return running && row.eta >= 0 ? formatDuration(row.eta) : "";
      case "connections":
        return running && row.connections > 0 ? String(row.connections) : "";
      case "added":
        return formatDate(row.createdAt, i18n.language);
      case "finished":
        return formatDate(row.finishedAt, i18n.language);
      case "category":
        return categoryLabel(row.fileName ?? "", row.url);
      case "folder":
        return row.directory;
      default:
        return "";
    }
  }

  const ratioOf = (row: DisplayRow) =>
    row.state === "completed" || row.state === "merging" || row.state === "mergeFailed"
      ? 1
      : progressRatio(row.downloaded, row.size);
  const percentOf = (row: DisplayRow) =>
    `${(Math.floor(ratioOf(row) * 1000) / 10).toLocaleString(i18n.language)}%`;
  const sortable = (id: ColumnId): id is SortColumn =>
    columns.all.find((column) => column.id === id)?.sortable ?? false;
</script>

<div
  class="table"
  role="grid"
  tabindex="0"
  aria-rowcount={items.length}
  aria-multiselectable="true"
>
  <div
    class="header"
    role="row"
    tabindex="-1"
    style:grid-template-columns={columns.template}
    oncontextmenu={onheadermenu}
  >
    {#each columns.visible as column (column.id)}
      <div
        class="th"
        class:end={column.align === "end"}
        role="columnheader"
        aria-sort={downloads.sort.column === column.id
          ? downloads.sort.descending
            ? "descending"
            : "ascending"
          : undefined}
      >
        {#if sortable(column.id)}
          {@const id = column.id}
          <button type="button" onclick={() => downloads.sortBy(id)}>
            {t(column.label)}
            {#if downloads.sort.column === column.id}
              <span class="arrow">{downloads.sort.descending ? "▾" : "▴"}</span>
            {/if}
          </button>
        {:else}
          <span class="label">{t(column.label)}</span>
        {/if}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <span class="resize" onpointerdown={(event) => startResize(event, column)}></span>
      </div>
    {/each}
    <div class="th filler"></div>
  </div>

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
            {@const row = downloads.display(item)}
            {#if row}
              <!-- Keyboard: arrows/Enter/Delete are handled by the page for the whole grid. -->
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                class="tr"
                class:selected={downloads.isSelected(item.key)}
                class:finished={isFinished(row.state)}
                role="row"
                tabindex="-1"
                aria-selected={downloads.isSelected(item.key)}
                title={row.url}
                style:grid-template-columns={columns.template}
                draggable={row.state === "completed"}
                ondragstart={(event) => ondragstart(event, item)}
                onclick={(event) => onrowclick(event, item)}
                ondblclick={() => api.showProgress(item.ids[0])}
                oncontextmenu={(event) => onrowmenu(event, item)}
              >
                {#each columns.visible as column (column.id)}
                  <div class="td" class:end={column.align === "end"} role="gridcell">
                    {#if column.id === "name"}
                      <span class="file"><Icon name="file" size={14} /></span>
                      <span class="ellipsis">{row.fileName ?? row.url}</span>
                    {:else if column.id === "status"}
                      {#if row.state === "running" || row.state === "paused"}
                        <span class="mini" class:paused={row.state === "paused"}>
                          <span class="fill" style:width="{ratioOf(row) * 100}%"></span>
                        </span>
                        <span class="percent">{percentOf(row)}</span>
                      {:else if row.state === "failed" && row.error}
                        <span class="ellipsis error">{errorMessage(row.error, t)}</span>
                      {:else if row.state === "mergeFailed" && row.group?.mergeError}
                        <span class="ellipsis error">{row.group.mergeError}</span>
                      {:else}
                        <StatusBadge state={row.state} />
                      {/if}
                    {:else}
                      <span class="ellipsis">{text(row, column.id)}</span>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onclose={() => (menu = null)} />
{/if}

<style>
  .table {
    display: flex;
    flex-direction: column;
    height: 100%;
    font-size: var(--text-sm);
  }
  .header {
    display: grid;
    flex: none;
    height: 34px;
    border-bottom: 1px solid var(--color-border);
    background: var(--color-surface);
    user-select: none;
  }
  .th {
    position: relative;
    display: flex;
    align-items: center;
    min-width: 0;
    padding: 0 var(--space-2);
    border-right: 1px solid var(--color-border);
    color: var(--color-text-muted);
    font-weight: var(--weight-medium);
  }
  .th.filler {
    border-right: 0;
  }
  .th.end {
    justify-content: flex-end;
  }
  .th button {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .th button:hover {
    color: var(--color-text);
  }
  .arrow {
    color: var(--color-accent);
  }
  .resize {
    position: absolute;
    top: 0;
    right: -4px;
    z-index: 1;
    width: 8px;
    height: 100%;
    cursor: col-resize;
  }
  .viewport {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: contain;
  }
  .spacer {
    position: relative;
  }
  .window {
    position: absolute;
    inset: 0 0 auto 0;
  }
  .tr {
    display: grid;
    height: 34px;
    border-bottom: 1px solid var(--color-border);
    cursor: default;
  }
  .tr:hover {
    background: var(--color-surface-hover);
  }
  .tr.selected {
    background: var(--color-accent-soft);
  }
  .td {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    padding: 0 var(--space-2);
    font-variant-numeric: tabular-nums;
  }
  .td.end {
    justify-content: flex-end;
  }
  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .file {
    display: flex;
    flex: none;
    color: var(--color-text-muted);
  }
  .finished .file {
    color: var(--color-success);
  }
  .mini {
    position: relative;
    flex: 1;
    height: 6px;
    border-radius: var(--radius-full);
    background: var(--color-track);
    overflow: hidden;
  }
  .fill {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: inherit;
    background: var(--color-accent);
  }
  .paused .fill {
    background: var(--color-warning);
  }
  .percent {
    flex: none;
    width: 4.2em;
    text-align: right;
  }
  .error {
    color: var(--color-danger);
  }
  .empty {
    flex: 1;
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
