// Actions on the selected lines of the list (toolbar, keyboard, context menu).
import { api } from "../api/client";
import type { MenuItem } from "../molecules/ContextMenu.svelte";
import type { Action } from "../molecules/DownloadActions.svelte";
import { t } from "../i18n/index.svelte";
import { perform } from "./actions";
import { downloads, isFinished, type Item, type RowState } from "./downloads.svelte";
import { settings } from "./settings.svelte";
import { ui } from "./ui.svelte";

const can: Record<Action, RowState[]> = {
  pause: ["running", "queued"],
  resume: ["paused", "failed", "cancelled"],
  restart: ["failed", "cancelled", "completed"],
  retryMerge: ["mergeFailed"],
  cancel: ["running", "queued", "paused", "failed"],
  remove: ["queued", "running", "paused", "failed", "mergeFailed", "cancelled", "completed"],
  open: ["completed"],
  reveal: ["completed", "running", "paused", "failed", "mergeFailed"],
};

export function allowed(items: Item[], action: Action): Item[] {
  return items.filter((item) => can[action].includes(downloads.itemState(item)));
}

export async function performOn(items: Item[], action: Action): Promise<void> {
  await Promise.allSettled(
    allowed(items, action).map((item) => {
      const row = downloads.display(item);
      return row ? perform(row, action, item.ids) : undefined;
    }),
  );
}

/** Every line that is downloading or waiting. */
export function stopAll(): Promise<void> {
  return performOn(downloads.allItems, "pause");
}

export function removeFinished(): void {
  const finished = downloads.allItems.filter((item) => downloads.itemState(item) === "completed");
  if (finished.length > 0) ui.askRemove(finished);
}

/** Main queue first, then the user's queues. */
export function queueOptions(): { value: string; label: string }[] {
  return [
    { value: "0", label: t("queue.main") },
    ...(settings.value?.queues ?? []).map((queue) => ({
      value: String(queue.id),
      label: queue.name,
    })),
  ];
}

export async function moveToQueue(items: Item[], queue: number): Promise<void> {
  const ids = items
    .filter((item) => !isFinished(downloads.itemState(item)))
    .flatMap((item) => item.ids);
  await Promise.allSettled(ids.map((id) => api.setQueue(id, queue)));
}

/** Menu for a right click on a line; acts on the whole selection. */
export function rowMenu(items: Item[]): MenuItem[] {
  const first = items[0];
  const row = first ? downloads.display(first) : undefined;
  const single = items.length === 1 && row !== undefined;
  const has = (action: Action) => allowed(items, action).length > 0;
  return [
    {
      label: t("action.open"),
      disabled: !single || !has("open"),
      onselect: () => void performOn(items, "open"),
    },
    {
      label: t("action.reveal"),
      disabled: !single || !has("reveal"),
      onselect: () => void performOn(items, "reveal"),
    },
    {
      label: t("action.showProgress"),
      disabled: !single || isFinished(downloads.itemState(first)),
      onselect: () => void api.showProgress(first.ids[0]),
    },
    { kind: "separator" },
    {
      label: t("action.resume"),
      disabled: !has("resume"),
      onselect: () => void performOn(items, "resume"),
    },
    {
      label: t("action.pause"),
      disabled: !has("pause"),
      onselect: () => void performOn(items, "pause"),
    },
    {
      label: t("action.restart"),
      disabled: !has("restart"),
      onselect: () => void performOn(items, "restart"),
    },
    ...(has("retryMerge")
      ? [
          {
            label: t("action.retryMerge"),
            onselect: () => void performOn(items, "retryMerge"),
          } satisfies MenuItem,
        ]
      : []),
    { kind: "separator" },
    ...queueOptions().map((option): MenuItem => ({
      kind: "check",
      label: t("action.moveToQueue", { queue: option.label }),
      checked: single && (downloads.rows[first.ids[0]]?.queue ?? 0) === Number(option.value),
      disabled: items.every((item) => isFinished(downloads.itemState(item))),
      onselect: () => void moveToQueue(items, Number(option.value)),
    })),
    { kind: "separator" },
    {
      label: t("action.copyAddress"),
      disabled: !single,
      onselect: () => void api.writeClipboard(row?.url ?? ""),
    },
    { kind: "separator" },
    { label: t("action.remove"), danger: true, onselect: () => ui.askRemove(items) },
  ];
}
