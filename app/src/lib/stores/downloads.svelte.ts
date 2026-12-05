// Download list state. Rows are deep-reactive, so a patch to one row's `speed` re-renders only
// the elements that read it. Patches arrive throttled from Rust and are applied once per frame.
import { api } from "../api/client";
import type { DownloadId } from "../api/bindings/DownloadId";
import type { DownloadState } from "../api/bindings/DownloadState";
import type { DownloadView } from "../api/bindings/DownloadView";
import type { LifecycleEvent } from "../api/bindings/LifecycleEvent";
import type { ProgressPatch } from "../api/bindings/ProgressPatch";

export type Row = DownloadView & { speed: number; eta: number; connections: number };
export type Filter = "all" | "active" | "finished";
/** `merging`: every part of a group finished and the tracks are being combined. */
export type RowState = DownloadState | "merging";
/** What one line of the list shows: a download, or the parts of a group added up. */
export type DisplayRow = Omit<Row, "state"> & { state: RowState };
/** One line of the list: a single download, or every part of a group. */
export type Item = { key: string; ids: DownloadId[] };

const PAGE = 100;
const FINISHED: DownloadState[] = ["completed", "cancelled"];

export const isFinished = (state: RowState) => state !== "merging" && FINISHED.includes(state);

/** The state a group shows: a failure or activity in any part wins over the others. */
export function groupState(states: DownloadState[]): RowState {
  for (const state of ["failed", "running", "queued", "paused"] as const) {
    if (states.includes(state)) return state;
  }
  return states.every((state) => state === "completed") ? "merging" : "cancelled";
}

/** Adds up the parts of a group into one row named after the combined file. */
export function aggregate(parts: Row[]): DisplayRow {
  const first = parts[0];
  const sizes = parts.map((part) => part.size);
  return {
    ...first,
    fileName: first.group?.name ?? first.fileName,
    state: groupState(parts.map((part) => part.state)),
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
  filter: Filter = $state("all");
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
  items: Item[] = $derived.by(() => {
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
    if (this.filter === "all") return items;
    const finished = this.filter === "finished";
    return items.filter((item) => isFinished(this.itemState(item)) === finished);
  });

  activeCount = $derived(this.ids.filter((id) => this.rows[id]?.state === "running").length);

  itemState(item: Item): RowState {
    if (item.ids.length === 1 && !this.rows[item.ids[0]]?.group) {
      return this.rows[item.ids[0]].state;
    }
    return groupState(item.ids.map((id) => this.rows[id].state));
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
  }
}

export const downloads = new DownloadStore();
