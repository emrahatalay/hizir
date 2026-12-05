<script lang="ts">
  // Label/value pairs in two columns (information and progress dialogs).
  let { items }: { items: { label: string; value: string; strong?: boolean }[] } = $props();
</script>

<dl>
  {#each items as item (item.label)}
    <dt>{item.label}</dt>
    <dd class:strong={item.strong} title={item.value}>{item.value}</dd>
  {/each}
</dl>

<style>
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px var(--space-4);
    margin: 0;
    font-size: var(--text-md);
  }
  dt {
    color: var(--color-text-muted);
  }
  dd {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .strong {
    font-weight: var(--weight-medium);
  }
</style>
