// The only module that talks to Tauri. Components and stores go through here.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { startDrag } from "@crabnebula/tauri-plugin-drag";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import type { DownloadDetails } from "./bindings/DownloadDetails";
import type { QuotaStatus } from "./bindings/QuotaStatus";
import type { GrabOptions } from "./bindings/GrabOptions";
import type { DownloadId } from "./bindings/DownloadId";
import type { DownloadPreview } from "./bindings/DownloadPreview";
import type { DownloadView } from "./bindings/DownloadView";
import type { LifecycleEvent } from "./bindings/LifecycleEvent";
import type { NewDownload } from "./bindings/NewDownload";
import type { ProgressPatch } from "./bindings/ProgressPatch";
import type { Settings } from "./bindings/Settings";

/** A page's links waiting in the link picker (see `flow.rs`). */
export type LinkOffer = { title: string; pageUrl: string; links: { url: string; text: string }[] };

/** Actions run when one download completes (see `after.rs`). */
export type AfterDone = {
  openFile: boolean;
  revealFile: boolean;
  playSound: boolean;
  powerOff: boolean;
};

/** Self-update state (see `update.rs`). */
export type UpdateStatus = { current: string; supported: boolean } & (
  | { phase: "idle" | "checking" | "upToDate" }
  | { phase: "available"; version: string }
  | { phase: "installing"; version: string; received: number; total: number | null }
  | { phase: "failed"; message: string }
);

export const api = {
  snapshot: () => invoke<DownloadView[]>("snapshot"),
  finished: (before: DownloadId | null, limit: number) =>
    invoke<DownloadView[]>("finished", { before, limit }),
  add: (download: NewDownload) => invoke<DownloadId>("add_download", { download }),
  pause: (id: DownloadId) => invoke<void>("pause", { id }),
  resume: (id: DownloadId) => invoke<void>("resume", { id }),
  restart: (id: DownloadId) => invoke<void>("restart", { id }),
  cancel: (id: DownloadId) => invoke<void>("cancel", { id }),
  remove: (id: DownloadId, deleteFile: boolean) => invoke<void>("remove", { id, deleteFile }),
  setQueue: (id: DownloadId, queue: number) => invoke<void>("set_queue", { id, queue }),
  setSpeedLimit: (id: DownloadId, limit: number | null) =>
    invoke<void>("set_speed_limit", { id, limit }),
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  getOffer: (id: number) => invoke<NewDownload | null>("get_offer", { id }),
  preview: (download: NewDownload) => invoke<DownloadPreview>("preview_download", { download }),
  acceptOffer: (id: number, download: NewDownload) =>
    invoke<DownloadId>("accept_offer", { id, download }),
  dismissOffer: (id: number) => invoke<void>("dismiss_offer", { id }),
  showProgress: (id: DownloadId) => invoke<void>("show_progress", { id }),
  closeWindow: () => invoke<void>("close_window"),
  getLinks: (id: number) => invoke<LinkOffer | null>("get_links", { id }),
  acceptLinks: (
    id: number,
    chosen: number[],
    directory: string | null,
    queue: number,
    startPaused: boolean,
  ) => invoke<number>("accept_links", { id, chosen, directory, queue, startPaused }),
  details: (id: DownloadId) => invoke<DownloadDetails | null>("download_details", { id }),
  quota: () => invoke<QuotaStatus>("download_quota"),
  grabSite: (options: GrabOptions) => invoke<number>("grab_site", { options }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  getAfterDone: (id: DownloadId) => invoke<AfterDone>("get_after_done", { id }),
  setAfterDone: (ids: DownloadId[], actions: AfterDone) =>
    invoke<void>("set_after_done", { ids, actions }),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  checkUpdate: () => invoke<UpdateStatus>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  resizeWindow: (width: number, height: number) => invoke<void>("resize_window", { width, height }),

  readClipboard: () => readText().catch(() => ""),
  writeClipboard: (text: string) => writeText(text).catch(() => undefined),
  pickFolder: async (): Promise<string | null> => {
    const selected = await openDialog({ directory: true, multiple: false });
    return typeof selected === "string" ? selected : null;
  },
  pickFile: async (): Promise<string | null> => {
    const selected = await openDialog({ directory: false, multiple: false });
    return typeof selected === "string" ? selected : null;
  },
  openFile: (path: string) => openPath(path),
  /** Drags finished files out of the window (to Finder, the desktop, a mail...). */
  dragFiles: (paths: string[], icon: string) =>
    startDrag({ item: paths, icon, mode: "copy" }).catch(() => undefined),
  revealFile: (path: string) => revealItemInDir(path),

  onProgress: (handler: (patches: ProgressPatch[]) => void): Promise<UnlistenFn> =>
    listen<ProgressPatch[]>("progress", (event) => handler(event.payload)),
  onUpdate: (handler: (status: UpdateStatus) => void): Promise<UnlistenFn> =>
    listen<UpdateStatus>("update", (event) => handler(event.payload)),
  onLifecycle: (handler: (event: LifecycleEvent) => void): Promise<UnlistenFn> =>
    listen<LifecycleEvent>("lifecycle", (event) => handler(event.payload)),
};

/** Joins folder and file name with the platform separator found in the folder. */
export function joinPath(directory: string, fileName: string): string {
  const separator = directory.includes("\\") && !directory.includes("/") ? "\\" : "/";
  return directory.endsWith(separator) ? directory + fileName : directory + separator + fileName;
}
