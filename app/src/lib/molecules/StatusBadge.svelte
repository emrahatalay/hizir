<script lang="ts">
  import Badge from "../atoms/Badge.svelte";
  import type { DownloadState } from "../api/bindings/DownloadState";
  import { t, type MessageKey } from "../i18n/index.svelte";

  let { state }: { state: DownloadState } = $props();

  const tones = {
    queued: "neutral",
    running: "accent",
    paused: "warning",
    completed: "success",
    failed: "danger",
    cancelled: "neutral",
  } as const;
</script>

<Badge tone={tones[state]}>{t(`state.${state}` as MessageKey)}</Badge>
