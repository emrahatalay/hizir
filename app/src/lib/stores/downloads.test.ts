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
  queue: 0,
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
    store.section = "finished";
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
    store.section = "finished";
    expect(store.items.map((item) => item.ids)).toEqual([]);
  });

  it("derives a group state", () => {
    expect(groupState(["completed", "completed"])).toBe("merging");
    expect(groupState(["completed", "paused"])).toBe("paused");
    expect(groupState(["running", "failed"])).toBe("failed");
  });

  it("sorts, searches and filters by category and queue", () => {
    const store = new DownloadStore();
    const named = (id: number, fileName: string, size: number, queue = 0) => ({
      ...view(id),
      fileName,
      size,
      queue,
    });
    store.onLifecycle({ type: "upserted", data: named(1, "b.zip", 300) });
    store.onLifecycle({ type: "upserted", data: named(2, "a.mp4", 100, 1) });
    store.onLifecycle({ type: "upserted", data: named(3, "c.pdf", 200) });
    store.sortBy("name");
    expect(store.items.map((item) => item.ids[0])).toEqual([2, 1, 3]);
    store.sortBy("size");
    expect(store.items.map((item) => item.ids[0])).toEqual([1, 3, 2]);
    store.search = "PDF";
    expect(store.items.map((item) => item.ids[0])).toEqual([3]);
    store.search = "";
    store.section = "category:video";
    expect(store.items.map((item) => item.ids[0])).toEqual([2]);
    store.section = "queue:1";
    expect(store.items.map((item) => item.ids[0])).toEqual([2]);
    expect(store.count("queue:0")).toBe(2);
  });

  it("selects with click, toggle and range", () => {
    const store = new DownloadStore();
    for (const id of [1, 2, 3, 4]) store.onLifecycle({ type: "upserted", data: view(id) });
    store.select("3");
    store.select("1", "range");
    expect(store.selection).toEqual(["3", "2", "1"]);
    store.select("4", "toggle");
    expect(store.selection).toEqual(["3", "2", "1", "4"]);
    store.onLifecycle({ type: "removed", data: 2 });
    expect(store.selection).toEqual(["3", "1", "4"]);
    expect(store.isSelected("4")).toBe(true);
    expect(store.isSelected("2")).toBe(false);
  });

  it("counts every sidebar section in one pass, matching the filters", () => {
    const store = new DownloadStore();
    store.onLifecycle({ type: "upserted", data: view(1, "completed") });
    store.onLifecycle({ type: "upserted", data: view(2) });
    store.onLifecycle({ type: "upserted", data: { ...view(3, "paused"), fileName: "a.mp4" } });
    for (const section of ["all", "finished", "unfinished", "queue:0", "category:video"]) {
      const expected = store.allItems.filter((item) => store.inSection(item, section)).length;
      expect(store.count(section), section).toBe(expected);
    }
    expect(store.count("all")).toBe(3);
    expect(store.count("queue:7")).toBe(0);
  });
});
