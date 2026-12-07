// Download list state. Rows are deep-reactive, so a patch to one row's `speed` re-renders only
// the elements that read it. Patches arrive throttled from Rust and are applied once per frame.
import { api } from "../api/client";
import type { DownloadId } from "../api/bindings/DownloadId";
import type { DownloadState } from "../api/bindings/DownloadState";
import type { DownloadView } from "../api/bindings/DownloadView";
import type { LifecycleEvent } from "../api/bindings/LifecycleEvent";
import type { ProgressPatch } from "../api/bindings/ProgressPatch";
import { builtInCategory } from "../domain/categories";

export type Row = DownloadView & { speed: number; eta: number; connections: number };
/** Sidebar section: `all`, `unfinished`, `finished`, `category:<id>` or `queue:<id>`. */
export type Section = string;
export type SortColumn = "name" | "size" | "status" | "speed" | "eta" | "added" | "finished";
export type Sort = { column: SortColumn; descending: boolean };
/** Decides which category a download belongs to (built-in rules plus the user's own). */
export type Categorizer = (fileName: string, url: string) => string;
/** `merging`: every part of a group finished and the tracks are being combined. */
export type RowState = DownloadState | "merging" | "mergeFailed";
/** What one line of the list shows: a download, or the parts of a group added up. */
export type DisplayRow = Omit<Row, "state"> & { state: RowState };
/** One line of the list: a single download, or every part of a group. */
export type Item = { key: string; ids: DownloadId[] };

const PAGE = 100;
const STATUS_ORDER: RowState[] = [
  "running",
  "merging",
  "queued",
  "paused",
  "failed",
  "mergeFailed",
  "cancelled",
  "completed",
];
const progressRatioOf = (row: DisplayRow) =>
  row.size ? Math.min(1, row.downloaded / row.size) : 0;
const FINISHED: DownloadState[] = ["completed", "cancelled"];

export const isFinished = (state: RowState) =>
  state !== "merging" && state !== "mergeFailed" && FINISHED.includes(state);

/** The state a group shows: a failure or activity in any part wins over the others. */
export function groupState(states: DownloadState[], mergeFailed = false): RowState {
  for (const state of ["failed", "running", "queued", "paused"] as const) {
    if (states.includes(state)) return state;
  }
  if (!states.every((state) => state === "completed")) return "cancelled";
  return mergeFailed ? "mergeFailed" : "merging";
}

/** Adds up the parts of a group into one row named after the combined file. */
export function aggregate(parts: Row[]): DisplayRow {
  const first = parts[0];
  const sizes = parts.map((part) => part.size);
  const mergeError = parts.find((part) => part.group?.mergeError)?.group?.mergeError;
  return {
    ...first,
    fileName: first.group?.name ?? first.fileName,
    group: first.group ? { ...first.group, mergeError } : null,
    state: groupState(
      parts.map((part) => part.state),
      Boolean(mergeError),
    ),
    error: parts.find((part) => part.error)?.error ?? null,
    size: sizes.every((size) => size !== null)
      ? sizes.reduce<number>((total, size) => total + (size ?? 0), 0)
      : null,
    downloaded: parts.reduce((total, part) => total + part.downloaded, 0),
    speed: parts.reduce((total, part) => total + part.speed, 0),
    eta: Math.max(...parts.map((part) => part.eta)),
    connections: parts.reduce((total, part) => total + part.connections, 0),
  };
}

function toRow(view: DownloadView, previous?: Row): Row {
  const live = view.state === "running";
  return {
    ...view,
    speed: live ? (previous?.speed ?? 0) : 0,
    eta: live ? (previous?.eta ?? -1) : -1,
    connections: live ? (previous?.connections ?? 0) : 0,
  };
}

export class DownloadStore {
  rows: Record<DownloadId, Row> = $state({});
  /** Newest first. */
  ids: DownloadId[] = $state([]);
  section: Section = $state("all");
  search = $state("");
  sort: Sort = $state({ column: "added", descending: true });
  /** Keys of the selected list items. */
  selection: string[] = $state([]);
  /** Selection anchor for Shift+click. */
  anchor: string | null = null;
  /** Replaced by the category store at start-up (tests keep the built-in rules). */
  categorize: Categorizer = $state((fileName: string) => builtInCategory(fileName));
  hasMoreFinished = $state(true);
  #loadingMore = false;
  // A plain buffer on purpose: nothing renders from it, so it must not be reactive.
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  #pending = new Map<DownloadId, ProgressPatch>();
  // Read through `||=` below, which the rule does not see.
  // eslint-disable-next-line no-unused-private-class-members
  #frame = 0;

  /** Lines of the list, newest first; parts of a group share one line. Reads only `group` and
   *  `state`, so progress patches do not rebuild it. */
  /** Every line before section, search and sort are applied. */
  allItems: Item[] = $derived.by(() => {
    const items: Item[] = [];
    // A local lookup inside a derived computation; nothing renders from it.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const groups = new Map<string, Item>();
    for (const id of this.ids) {
      const key = this.rows[id]?.group?.key;
      if (key === undefined) {
        items.push({ key: String(id), ids: [id] });
        continue;
      }
      const existing = groups.get(key);
      if (existing) {
        existing.ids.push(id);
      } else {
        const item = { key: `group:${key}`, ids: [id] };
        groups.set(key, item);
        items.push(item);
      }
    }
    // Parts are listed in the order they were added (video first).
    for (const item of groups.values()) item.ids.sort((a, b) => a - b);
    return items;
  });

  /** Lines shown: section and search applied, then sorted. */
  items: Item[] = $derived.by(() => {
    const needle = this.search.trim().toLowerCase();
    const shown = this.allItems.filter(
      (item) => this.inSection(item, this.section) && (!needle || this.#matches(item, needle)),
    );
    const { column, descending } = this.sort;
    if (column === "added" && descending) return shown;
    // Each key is computed once per item, not per comparison.
    const keyed = shown.map((item) => ({ item, key: this.#sortKey(item, column) }));
    keyed.sort((a, b) => {
      const order =
        typeof a.key === "string" && typeof b.key === "string"
          ? a.key.localeCompare(b.key)
          : Number(a.key) - Number(b.key);
      return descending ? -order : order;
    });
    return keyed.map((entry) => entry.item);
  });

  /** The selection as a set: rows ask `isSelected` on every render, and Cmd+A selects them all.
   *  Rebuilt from `selection`, never mutated, so it needs no reactive set. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  selectedKeys: ReadonlySet<string> = $derived(new Set(this.selection));

  selectedItems: Item[] = $derived(this.items.filter((item) => this.selectedKeys.has(item.key)));

  /** Line counts of every sidebar section, built in one pass over the list. */
  counts: ReadonlyMap<Section, number> = $derived.by(() => {
    // A local tally inside a derived computation; nothing renders from it directly.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const counts = new Map<Section, number>();
    const bump = (section: Section) => counts.set(section, (counts.get(section) ?? 0) + 1);
    for (const item of this.allItems) {
      const finished = isFinished(this.itemState(item));
      const first = this.rows[item.ids[0]];
      bump("all");
      bump(finished ? "finished" : "unfinished");
      bump(`category:${this.categorize(this.#name(item), first?.url ?? "")}`);
      if (!finished) bump(`queue:${first?.queue ?? 0}`);
    }
    return counts;
  });

  isSelected(key: string): boolean {
    return this.selectedKeys.has(key);
  }

  inSection(item: Item, section: Section): boolean {
    const state = this.itemState(item);
    if (section === "all") return true;
    if (section === "unfinished") return !isFinished(state);
    if (section === "finished") return isFinished(state);
    const [kind, id] = section.split(":");
    if (kind === "category") {
      return this.categorize(this.#name(item), this.rows[item.ids[0]]?.url ?? "") === id;
    }
    if (kind === "queue") {
      return !isFinished(state) && (this.rows[item.ids[0]]?.queue ?? 0) === Number(id);
    }
    return true;
  }

  count(section: Section): number {
    return this.counts.get(section) ?? 0;
  }

  /** Click selects one line; Cmd/Ctrl toggles; Shift extends from the anchor. */
  select(key: string, mode: "only" | "toggle" | "range" = "only"): void {
    if (mode === "toggle") {
      this.selection = this.selectedKeys.has(key)
        ? this.selection.filter((other) => other !== key)
        : [...this.selection, key];
      this.anchor = key;
    } else if (mode === "range" && this.anchor !== null) {
      const keys = this.items.map((item) => item.key);
      const [from, to] = [keys.indexOf(this.anchor), keys.indexOf(key)].sort((a, b) => a - b);
      this.selection = from < 0 ? [key] : keys.slice(from, to + 1);
    } else {
      this.selection = [key];
      this.anchor = key;
    }
  }

  selectAll(): void {
    this.selection = this.items.map((item) => item.key);
  }

  sortBy(column: SortColumn): void {
    this.sort =
      this.sort.column === column
        ? { column, descending: !this.sort.descending }
        : { column, descending: column !== "name" };
  }

  /** The row an item shows: the download itself or its parts added up. */
  display(item: Item): DisplayRow | undefined {
    const parts = item.ids.map((id) => this.rows[id]).filter(Boolean);
    if (parts.length === 0) return undefined;
    return parts.length === 1 && !parts[0].group ? parts[0] : aggregate(parts);
  }

  #name(item: Item): string {
    const row = this.rows[item.ids[0]];
    return row?.group?.name ?? row?.fileName ?? row?.url ?? "";
  }

  #matches(item: Item, needle: string): boolean {
    const row = this.rows[item.ids[0]];
    return (
      this.#name(item).toLowerCase().includes(needle) ||
      (row?.url.toLowerCase().includes(needle) ?? false)
    );
  }

  #sortKey(item: Item, column: SortColumn): string | number {
    const row = this.display(item);
    if (!row) return 0;
    switch (column) {
      case "name":
        return this.#name(item).toLowerCase();
      case "size":
        return row.size ?? -1;
      case "status":
        return STATUS_ORDER.indexOf(row.state) * 2 + progressRatioOf(row);
      case "speed":
        return row.speed;
      case "eta":
        return row.eta < 0 ? Number.MAX_SAFE_INTEGER : row.eta;
      case "added":
        return row.createdAt;
      case "finished":
        return row.finishedAt ?? 0;
    }
  }

  activeCount = $derived(this.ids.filter((id) => this.rows[id]?.state === "running").length);

  itemState(item: Item): RowState {
    if (item.ids.length === 1 && !this.rows[item.ids[0]]?.group) {
      return this.rows[item.ids[0]].state;
    }
    const mergeFailed = item.ids.some((id) => Boolean(this.rows[id]?.group?.mergeError));
    return groupState(
      item.ids.map((id) => this.rows[id].state),
      mergeFailed,
    );
  }

  async load(): Promise<void> {
    const [active, finished] = await Promise.all([api.snapshot(), api.finished(null, PAGE)]);
    const rows: Record<DownloadId, Row> = {};
    for (const view of [...active, ...finished]) rows[view.id] = toRow(view);
    this.rows = rows;
    this.ids = Object.keys(rows)
      .map(Number)
      .sort((a, b) => b - a);
    this.hasMoreFinished = finished.length === PAGE;
  }

  async loadMoreFinished(): Promise<void> {
    if (!this.hasMoreFinished || this.#loadingMore) return;
    this.#loadingMore = true;
    try {
      const oldest = this.ids.filter((id) => isFinished(this.rows[id].state)).at(-1) ?? null;
      const page = await api.finished(oldest, PAGE);
      for (const view of page) this.#insert(view);
      this.hasMoreFinished = page.length === PAGE;
    } finally {
      this.#loadingMore = false;
    }
  }

  onLifecycle = (event: LifecycleEvent): void => {
    if (event.type === "upserted") this.#insert(event.data);
    else if (event.type === "removed") this.#remove(event.data);
  };

  /** Queues patches; they are merged and applied on the next animation frame. */
  onProgress = (patches: ProgressPatch[]): void => {
    for (const patch of patches) {
      this.#pending.set(patch.id, { ...this.#pending.get(patch.id), ...patch });
    }
    this.#frame ||= requestAnimationFrame(() => {
      this.#frame = 0;
      this.applyPatches([...this.#pending.values()]);
      this.#pending.clear();
    });
  };

  applyPatches(patches: ProgressPatch[]): void {
    for (const patch of patches) {
      const row = this.rows[patch.id];
      if (!row) continue;
      if (patch.downloaded !== undefined) row.downloaded = patch.downloaded;
      if (patch.speed !== undefined) row.speed = patch.speed;
      if (patch.eta !== undefined) row.eta = patch.eta;
      if (patch.connections !== undefined) row.connections = patch.connections;
    }
  }

  #insert(view: DownloadView): void {
    const exists = view.id in this.rows;
    this.rows[view.id] = toRow(view, this.rows[view.id]);
    if (!exists) {
      const index = this.ids.findIndex((id) => id < view.id);
      if (index === -1) this.ids.push(view.id);
      else this.ids.splice(index, 0, view.id);
    }
  }

  #remove(id: DownloadId): void {
    delete this.rows[id];
    this.ids = this.ids.filter((other) => other !== id);
    this.selection = this.selection.filter((key) => key !== String(id));
  }
}

export const downloads = new DownloadStore();
