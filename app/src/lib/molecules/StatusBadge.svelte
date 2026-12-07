<script lang="ts">
  import Badge from "../atoms/Badge.svelte";
  import type { RowState } from "../stores/downloads.svelte";
  import { t, type MessageKey } from "../i18n/index.svelte";

  let { state }: { state: RowState } = $props();

  const tones = {
    queued: "neutral",
    running: "accent",
    paused: "warning",
    completed: "success",
    failed: "danger",
    cancelled: "neutral",
    merging: "accent",
    mergeFailed: "danger",
  } as const;
</script>

<Badge tone={tones[state]}>{t(`state.${state}` as MessageKey)}</Badge>
