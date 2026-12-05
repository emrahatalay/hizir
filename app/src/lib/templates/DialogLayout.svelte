<script lang="ts">
  // Frame of the small dialog windows (information, progress): title, body, button row.
  import type { Snippet } from "svelte";

  let {
    title,
    compact = false,
    children,
    footer,
  }: { title: string; compact?: boolean; children: Snippet; footer: Snippet } = $props();
</script>

<div class="dialog" class:compact>
  <h1 {title}>{title}</h1>
  <div class="body">{@render children()}</div>
  <footer>{@render footer()}</footer>
</div>

<style>
  .dialog {
    display: flex;
    flex-direction: column;
    height: 100vh;
    background: var(--color-surface);
    color: var(--color-text);
  }
  h1 {
    margin: 0;
    padding: var(--space-4) var(--space-5) var(--space-3);
    font-size: var(--text-lg);
    font-weight: var(--weight-semibold);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 var(--space-5);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .compact h1 {
    padding: var(--space-3) var(--space-4) var(--space-2);
    font-size: var(--text-md);
  }
  .compact .body {
    padding: 0 var(--space-4);
    gap: var(--space-2);
  }
  .compact footer {
    padding: var(--space-2) var(--space-4);
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5) var(--space-4);
    border-top: 1px solid var(--color-border);
    background: var(--color-bg);
  }
</style>
