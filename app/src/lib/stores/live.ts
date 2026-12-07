// Live download list for the windows that show it (main and progress): category rules, the
// event listeners and the first page of downloads. Imported lazily so the small dialog windows
// (information, link picker) never load the download store.
import { api } from "../api/client";
import { categories } from "./categories.svelte";
import { downloads } from "./downloads.svelte";

/** Starts listening; the returned function stops it. */
export function startLive(): () => void {
  downloads.categorize = categories.of;
  const listeners = Promise.all([
    api.onProgress(downloads.onProgress),
    api.onLifecycle(downloads.onLifecycle),
  ]);
  void downloads.load();
  return () => void listeners.then((unlisten) => unlisten.forEach((stop) => stop()));
}
