<script lang="ts">
  import Button from "../atoms/Button.svelte";
  import type { RowState } from "../stores/downloads.svelte";
  import { t } from "../i18n/index.svelte";

  export type Action =
    "pause" | "resume" | "restart" | "retryMerge" | "cancel" | "remove" | "open" | "reveal";

  let { state, onaction }: { state: RowState; onaction: (action: Action) => void } = $props();
</script>

<div class="actions">
  {#if state === "running" || state === "queued"}
    <Button
      variant="ghost"
      iconOnly
      icon="pause"
      label={t("action.pause")}
      onclick={() => onaction("pause")}
    />
  {:else if state === "paused" || state === "failed"}
    <Button
      variant="ghost"
      iconOnly
      icon="play"
      label={t("action.resume")}
      onclick={() => onaction("resume")}
    />
  {/if}
  {#if state === "failed" || state === "cancelled"}
    <Button
      variant="ghost"
      iconOnly
      icon="restart"
      label={t("action.restart")}
      onclick={() => onaction("restart")}
    />
  {/if}
  {#if state === "completed"}
    <Button
      variant="ghost"
      iconOnly
      icon="file"
      label={t("action.open")}
      onclick={() => onaction("open")}
    />
    <Button
      variant="ghost"
      iconOnly
      icon="folder"
      label={t("action.reveal")}
      onclick={() => onaction("reveal")}
    />
  {/if}
  {#if state === "mergeFailed"}
    <Button
      variant="ghost"
      iconOnly
      icon="restart"
      label={t("action.retryMerge")}
      onclick={() => onaction("retryMerge")}
    />
    <Button
      variant="ghost"
      iconOnly
      icon="folder"
      label={t("action.reveal")}
      onclick={() => onaction("reveal")}
    />
  {/if}
  {#if state === "merging"}
    <!-- Nothing to control while ffmpeg combines the tracks (a few seconds). -->
  {:else if state === "completed" || state === "cancelled" || state === "mergeFailed"}
    <Button
      variant="ghost"
      iconOnly
      icon="trash"
      label={t("action.remove")}
      onclick={() => onaction("remove")}
    />
  {:else}
    <Button
      variant="danger"
      iconOnly
      icon="x"
      label={t("action.cancel")}
      onclick={() => onaction("cancel")}
    />
  {/if}
</div>

<style>
  .actions {
    display: flex;
    gap: 2px;
  }
</style>
