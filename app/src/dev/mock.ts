// Browser-only development mock: lets the UI run in a plain browser (vite dev) without the
// Rust backend. Loaded from main.ts only in dev builds and only outside Tauri.
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { DownloadView } from "../lib/api/bindings/DownloadView";
import type { Settings } from "../lib/api/bindings/Settings";

const MIB = 1024 * 1024;
const now = Date.now();

let settings: Settings = {
  theme: "system",
  language: null,
  downloadDir: "/Users/demo/Downloads",
  connections: { mode: "adaptive" },
  maxConnections: 16,
  maxPerHost: 16,
  maxConcurrent: 3,
  globalSpeedLimit: null,
  categorize: true,
  queueWindow: null,
  shutdownWhenDone: false,
  maxRetries: 6,
  captureBrowser: true,
  proxy: null,
  confirmDownloads: true,
  showProgressWindow: true,
};

const view = (
  id: number,
  name: string,
  state: DownloadView["state"],
  size: number,
  done: number,
): DownloadView => ({
  id,
  url: `https://example.com/${name}`,
  fileName: name,
  directory: settings.downloadDir,
  state,
  error: state === "failed" ? { kind: "http", detail: 404 } : null,
  size,
  downloaded: done,
  createdAt: now - id * 60_000,
  finishedAt: state === "completed" ? now - id * 30_000 : null,
  group: null,
});

/** The video and audio tracks of one media download. */
const part = (view: DownloadView): DownloadView => ({
  ...view,
  group: { key: "media-demo", name: "Big Buck Bunny.mp4" },
});

const active = [
  part(view(8, "Big Buck Bunny.part1.mp4", "running", 182 * MIB, 73 * MIB)),
  part(view(9, "Big Buck Bunny.part2.m4a", "completed", 14 * MIB, 14 * MIB)),
  view(6, "ubuntu-26.04-desktop-amd64.iso", "running", 6200 * MIB, 2100 * MIB),
  view(5, "big-dataset.tar.zst", "running", 1800 * MIB, 1500 * MIB),
  view(4, "movie-trailer-4k.mp4", "paused", 900 * MIB, 120 * MIB),
  view(3, "missing-file.zip", "failed", 0, 0),
];
const finished = [
  view(2, "report.pdf", "completed", 3 * MIB, 3 * MIB),
  view(1, "song.flac", "completed", 42 * MIB, 42 * MIB),
];

mockIPC(
  (cmd, args) => {
    switch (cmd) {
      case "snapshot":
        return active;
      case "finished":
        return (args as { before: number | null }).before === null ? finished : [];
      case "get_settings":
        return settings;
      case "save_settings":
        settings = (args as { settings: Settings }).settings;
        return settings;
      case "resize_window":
        return null;
      case "add_download":
        return 7;
      case "get_offer":
        return {
          sources: ["https://releases.example.com/tools/hizir-demo-2.4.1.dmg"],
          headers: [],
          fileName: null,
          directory: null,
          connections: null,
          speedLimit: null,
          checksum: null,
          startPaused: false,
          group: null,
        };
      case "preview_download":
        return {
          fileName: "hizir-demo-2.4.1.dmg",
          size: 148 * MIB,
          resumable: true,
          directory: `${settings.downloadDir}/Programs`,
        };
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);

// Fake live progress for the running rows.
const progress = new Map([
  [8, 73 * MIB],
  [6, 2100 * MIB],
  [5, 1500 * MIB],
]);
setInterval(() => {
  const patches = [...progress].map(([id, done]) => {
    const speed = (id === 6 ? 38 : 12) * MIB;
    const next = done + speed / 4;
    progress.set(id, next);
    return { id, downloaded: next, speed, eta: 120, connections: id === 6 ? 12 : 6 };
  });
  void emit("progress", patches);
}, 250);
