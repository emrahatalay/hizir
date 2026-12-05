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

const PAGE = 100;
const FINISHED: DownloadState[] = ["completed", "cancelled"];

export const isFinished = (state: DownloadState) => FINISHED.includes(state);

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

  visible: DownloadId[] = $derived.by(() => {
    if (this.filter === "all") return this.ids;
    const finished = this.filter === "finished";
    return this.ids.filter((id) => isFinished(this.rows[id].state) === finished);
  });

  activeCount = $derived(this.ids.filter((id) => this.rows[id]?.state === "running").length);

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
