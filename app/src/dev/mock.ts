// Browser-only development mock: lets the UI run in a plain browser (vite dev) without the
// Rust backend. Loaded from main.ts only in dev builds and only outside Tauri.
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { DownloadView } from "../lib/api/bindings/DownloadView";
import type { Settings } from "../lib/api/bindings/Settings";

const MIB = 1024 * 1024;
const now = Math.floor(Date.now() / 1000);

let settings: Settings = {
  theme: "system",
  language: null,
  downloadDir: "/Users/demo/Downloads",
  connections: { mode: "adaptive" },
  maxConnections: 16,
  maxPerHost: 16,
  maxConcurrent: 3,
  globalSpeedLimit: null,
  hourlyQuota: 1024 * 1024 * 1024,
  virusScan: {
    enabled: true,
    program: "/opt/homebrew/bin/clamscan",
    arguments: "--no-summary {file}",
  },
  autoUpdate: true,
  siteLogins: [{ host: "files.example.com", username: "emre", password: "", hasPassword: true }],
  categorize: true,
  queueWindow: null,
  shutdownWhenDone: false,
  maxRetries: 6,
  captureBrowser: true,
  proxy: null,
  confirmDownloads: true,
  showProgressWindow: true,
  categories: [
    {
      id: "c1",
      name: "Disk images",
      extensions: ["iso", "img"],
      hosts: [],
      directory: null,
    },
  ],
  queues: [
    {
      id: 1,
      name: "Night",
      maxConcurrent: 2,
      window: { startMinute: 23 * 60, stopMinute: 7 * 60, days: 0x7f },
    },
  ],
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
  createdAt: now - id * 3600,
  finishedAt: state === "completed" ? now - id * 1800 : null,
  group: null,
  queue: id === 4 ? 1 : 0,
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

let autostart = false;
let update: Record<string, unknown> = { current: "0.1.2", supported: true, phase: "idle" };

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
      case "get_autostart":
        return autostart;
      case "set_autostart":
        autostart = (args as { enabled: boolean }).enabled;
        return autostart;
      case "update_status":
        return update;
      case "check_update":
        return new Promise((resolve) =>
          setTimeout(() => {
            update = { ...update, phase: "available", version: "0.2.0" };
            resolve(update);
          }, 800),
        );
      case "install_update":
        update = { ...update, phase: "installing", version: "0.2.0", received: 0, total: null };
        return null;
      case "grab_site":
        return new Promise((resolve) => setTimeout(() => resolve(7), 1200));
      case "download_quota":
        return {
          limit: settings.hourlyQuota,
          used: 742 * 1024 * 1024,
          resetsIn: 23 * 60,
          exhausted: false,
        };
      case "download_details":
        return details((args as { id: number }).id);
      case "get_after_done":
        return afterDone;
      case "set_after_done":
        afterDone = (args as { actions: typeof afterDone }).actions;
        return null;
      case "add_download":
        return 7;
      case "get_links":
        return {
          title: "Example download page",
          pageUrl: "https://example.com/downloads",
          links: [
            { url: "https://example.com/files/setup-2.4.dmg", text: "macOS build" },
            { url: "https://example.com/files/setup-2.4.exe", text: "Windows build" },
            { url: "https://example.com/files/manual.pdf", text: "User manual" },
            { url: "https://example.com/files/source.tar.gz", text: "Source code" },
            { url: "https://cdn.example.com/media/intro.mp4", text: "Intro video" },
            { url: "https://cdn.example.com/media/theme.mp3", text: "Theme music" },
            { url: "https://example.com/files/disk.iso", text: "Install disk" },
            { url: "https://example.com/about", text: "Hakkında" },
            { url: "https://example.com/blog/index.php", text: "Blog" },
          ],
        };
      case "accept_links":
        return 3;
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

let afterDone = { openFile: false, revealFile: false, playSound: true, powerOff: false };

// Fake live progress for the running rows; speeds wander so the graph has a shape, and a
// finished row starts over.
const progress = new Map([
  [8, 73 * MIB],
  [6, 2100 * MIB],
  [5, 1500 * MIB],
]);
const sizeOf = (id: number) => active.find((row) => row.id === id)?.size ?? 1;
let tick = 0;
setInterval(() => {
  tick += 1;
  const patches = [...progress].map(([id, done]) => {
    const base = id === 6 ? 38 : 12;
    const speed = Math.max(1, base * (1 + 0.35 * Math.sin(tick / 9 + id) + 0.1 * Math.random()));
    let next = done + (speed * MIB) / 4;
    if (next >= sizeOf(id)) next = sizeOf(id) * 0.05;
    progress.set(id, next);
    return { id, downloaded: next, speed: speed * MIB, eta: 120, connections: id === 6 ? 12 : 6 };
  });
  void emit("progress", patches);
}, 250);

/** Six connections over equal parts, each as far along as the whole download. */
function details(id: number) {
  const row = active.find((entry) => entry.id === id);
  if (!row) return null;
  const size = row.size ?? 0;
  const done = progress.get(id) ?? row.downloaded;
  const running = progress.has(id);
  const count = 6;
  const part = size / count;
  const ratio = size ? done / size : 0;
  const segments = Array.from({ length: count }, (_, index) => {
    const start = Math.round(index * part);
    const end = Math.round((index + 1) * part);
    const wobble = Math.min(1, Math.max(0, ratio + 0.08 * Math.sin(index * 1.7)));
    return { start, head: Math.round(start + (end - start) * wobble), end, active: running };
  }).filter((segment) => segment.head < segment.end);
  return {
    id,
    phase: running ? "receiving" : "idle",
    attempt: 0,
    maxRetries: settings.maxRetries,
    size,
    speedLimit: null,
    segments,
    connections: running
      ? segments.map((segment, index) => ({
          number: index + 1,
          state: index === 4 ? "retrying" : index === 5 ? "connecting" : "receiving",
          downloaded: segment.head - segment.start,
          attempt: index === 4 ? 2 : 0,
        }))
      : [],
  };
}
