<script lang="ts">
  import type { Snippet } from "svelte";

  let { children }: { children: Snippet } = $props();
</script>

<div class="settings-layout">{@render children()}</div>

<style>
  .settings-layout {
    height: 100%;
    overflow-y: auto;
  }
</style>
