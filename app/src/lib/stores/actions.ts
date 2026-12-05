// User actions on a download row: maps a UI intent to API calls.
import { api, joinPath } from "../api/client";
import type { FailureReason } from "../api/bindings/FailureReason";
import type { MessageKey } from "../i18n/index.svelte";
import type { Action } from "../molecules/DownloadActions.svelte";
import type { Row } from "./downloads.svelte";

export async function perform(row: Row, action: Action): Promise<void> {
  const path = row.fileName ? joinPath(row.directory, row.fileName) : null;
  switch (action) {
    case "pause":
      return api.pause(row.id);
    case "resume":
      return api.resume(row.id);
    case "restart":
      return api.restart(row.id);
    case "cancel":
      return api.cancel(row.id);
    case "remove":
      return api.remove(row.id, false);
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
