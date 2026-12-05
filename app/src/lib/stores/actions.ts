// User actions on a download row: maps a UI intent to API calls.
import { api, joinPath } from "../api/client";
import type { FailureReason } from "../api/bindings/FailureReason";
import type { MessageKey } from "../i18n/index.svelte";
import type { Action } from "../molecules/DownloadActions.svelte";
import type { DownloadId } from "../api/bindings/DownloadId";
import type { DisplayRow } from "./downloads.svelte";

/** `ids`: every download behind the row (the parts of a group); defaults to the row itself. */
export async function perform(
  row: DisplayRow,
  action: Action,
  ids: DownloadId[] = [row.id],
): Promise<void> {
  const path = row.fileName ? joinPath(row.directory, row.fileName) : null;
  const each = async (call: (id: DownloadId) => Promise<void>) => {
    await Promise.all(ids.map(call));
  };
  switch (action) {
    case "pause":
      return each((id) => api.pause(id));
    case "resume":
      return each((id) => api.resume(id));
    case "restart":
      return each((id) => api.restart(id));
    case "cancel":
      return each((id) => api.cancel(id));
    case "remove":
      return each((id) => api.remove(id, false));
    case "open":
      if (path) await api.openFile(path);
      return;
    case "reveal":
      if (path) await api.revealFile(path);
      return;
  }
}

export function errorMessage(
  reason: FailureReason,
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
): string {
  switch (reason.kind) {
    case "http":
      return t("error.http", { status: reason.detail });
    case "network":
      return t("error.network");
    case "sourceChanged":
      return t("error.sourceChanged");
    case "insufficientSpace":
      return t("error.insufficientSpace");
    case "checksumMismatch":
      return t("error.checksumMismatch");
    case "storage":
      return t("error.storage");
    case "unsupported":
      return t("error.unsupported");
  }
}
