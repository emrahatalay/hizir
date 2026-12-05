<script lang="ts">
  import type { Snippet } from "svelte";

  // CSS-only tooltip: no positioning library, shown on hover and keyboard focus.
  let { text, children }: { text: string; children: Snippet } = $props();
</script>

<span class="tooltip" data-tip={text}>{@render children()}</span>

<style>
  .tooltip {
    position: relative;
    display: inline-flex;
  }
  .tooltip::after {
    content: attr(data-tip);
    position: absolute;
    bottom: calc(100% + 6px);
    left: 50%;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--color-text);
    color: var(--color-bg);
    font-size: var(--text-xs);
    white-space: nowrap;
    opacity: 0;
    transform: translate(-50%, 2px);
    pointer-events: none;
    transition:
      opacity var(--duration-fast) var(--ease),
      transform var(--duration-fast) var(--ease);
    z-index: 10;
  }
  .tooltip:hover::after,
  .tooltip:focus-within::after {
    opacity: 1;
    transform: translate(-50%, 0);
  }
</style>
