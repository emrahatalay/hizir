import { describe, expect, it, vi } from "vitest";

vi.mock("../api/client", () => ({ api: {} }));

const { DownloadStore, aggregate, groupState } = await import("./downloads.svelte");

type State = "running" | "completed" | "paused" | "failed";

const view = (id: number, state: State = "running", group: string | null = null) => ({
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
  group: group === null ? null : { key: group, name: `${group}.mp4` },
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
    expect(store.items.map((item) => item.ids)).toEqual([[1]]);
    store.onLifecycle({ type: "removed", data: 1 });
    expect(store.items).toEqual([]);
  });

  it("shows the parts of a group as one line", () => {
    const store = new DownloadStore();
    store.onLifecycle({ type: "upserted", data: view(1) });
    store.onLifecycle({ type: "upserted", data: view(2, "running", "clip") });
    store.onLifecycle({ type: "upserted", data: view(3, "completed", "clip") });
    expect(store.items.map((item) => item.ids)).toEqual([[2, 3], [1]]);
    store.applyPatches([
      { id: 2, downloaded: 40, speed: 10 },
      { id: 3, downloaded: 100 },
    ]);
    const row = aggregate([store.rows[2], store.rows[3]]);
    expect(row.fileName).toBe("clip.mp4");
    expect(row.state).toBe("running");
    expect(row.size).toBe(200);
    expect(row.downloaded).toBe(140);
    expect(row.speed).toBe(10);
    store.filter = "finished";
    expect(store.items.map((item) => item.ids)).toEqual([]);
  });

  it("derives a group state", () => {
    expect(groupState(["completed", "completed"])).toBe("merging");
    expect(groupState(["completed", "paused"])).toBe("paused");
    expect(groupState(["running", "failed"])).toBe("failed");
  });
});
