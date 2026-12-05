import { describe, expect, it, vi } from "vitest";

vi.mock("../api/client", () => ({ api: {} }));

const { DownloadStore } = await import("./downloads.svelte");

const view = (id: number, state: "running" | "completed" = "running") => ({
  id,
  url: `https://example.com/${id}`,
  fileName: `${id}.bin`,
  directory: "/tmp",
  state,
  error: null,
  size: 100,
  downloaded: 0,
  createdAt: 0,
  finishedAt: null,
});

describe("DownloadStore", () => {
  it("keeps newest first and applies partial patches", () => {
    const store = new DownloadStore();
    store.onLifecycle({ type: "upserted", data: view(1) });
    store.onLifecycle({ type: "upserted", data: view(3) });
    store.onLifecycle({ type: "upserted", data: view(2) });
    expect(store.ids).toEqual([3, 2, 1]);
    store.applyPatches([{ id: 2, speed: 50 }]);
    expect(store.rows[2].speed).toBe(50);
    expect(store.rows[2].downloaded).toBe(0);
  });

  it("filters finished rows and removes rows", () => {
    const store = new DownloadStore();
    store.onLifecycle({ type: "upserted", data: view(1, "completed") });
    store.onLifecycle({ type: "upserted", data: view(2) });
    store.filter = "finished";
    expect(store.visible).toEqual([1]);
    store.onLifecycle({ type: "removed", data: 1 });
    expect(store.visible).toEqual([]);
  });
});
