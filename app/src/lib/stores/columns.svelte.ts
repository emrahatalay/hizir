// Columns of the download table: which are shown, in what width. Remembered per machine.
import type { MessageKey } from "../i18n/index.svelte";
import type { SortColumn } from "./downloads.svelte";

export type ColumnId = SortColumn | "connections" | "folder" | "category";

export type Column = {
  id: ColumnId;
  label: MessageKey;
  width: number;
  visible: boolean;
  sortable: boolean;
  align?: "end";
};

const DEFAULTS: Column[] = [
  { id: "name", label: "column.name", width: 300, visible: true, sortable: true },
  { id: "size", label: "column.size", width: 90, visible: true, sortable: true, align: "end" },
  { id: "status", label: "column.status", width: 170, visible: true, sortable: true },
  { id: "speed", label: "column.speed", width: 95, visible: true, sortable: true, align: "end" },
  { id: "eta", label: "column.eta", width: 80, visible: true, sortable: true, align: "end" },
  {
    id: "connections",
    label: "column.connections",
    width: 80,
    visible: false,
    sortable: false,
    align: "end",
  },
  { id: "added", label: "column.added", width: 130, visible: true, sortable: true },
  { id: "finished", label: "column.finished", width: 130, visible: false, sortable: true },
  { id: "category", label: "column.category", width: 100, visible: false, sortable: false },
  { id: "folder", label: "column.folder", width: 200, visible: false, sortable: false },
];

const KEY = "hizir.columns";
const MIN_WIDTH = 48;

type Saved = { id: ColumnId; width: number; visible: boolean }[];

function load(): Column[] {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "[]") as Saved;
    return DEFAULTS.map((column) => {
      const own = saved.find((entry) => entry.id === column.id);
      return own ? { ...column, width: own.width, visible: own.visible } : { ...column };
    });
  } catch {
    return DEFAULTS.map((column) => ({ ...column }));
  }
}

class ColumnStore {
  all: Column[] = $state(load());
  visible: Column[] = $derived(this.all.filter((column) => column.visible));
  /** CSS grid template shared by the header and every row. */
  template = $derived(this.visible.map((column) => `${column.width}px`).join(" ") + " 1fr");

  toggle(id: ColumnId): void {
    const column = this.all.find((entry) => entry.id === id);
    // The name column always stays.
    if (!column || id === "name") return;
    column.visible = !column.visible;
    this.#save();
  }

  resize(id: ColumnId, width: number): void {
    const column = this.all.find((entry) => entry.id === id);
    if (!column) return;
    column.width = Math.max(MIN_WIDTH, Math.round(width));
    this.#save();
  }

  reset(): void {
    this.all = DEFAULTS.map((column) => ({ ...column }));
    this.#save();
  }

  #save(): void {
    const saved: Saved = this.all.map(({ id, width, visible }) => ({ id, width, visible }));
    localStorage.setItem(KEY, JSON.stringify(saved));
  }
}

export const columns = new ColumnStore();
