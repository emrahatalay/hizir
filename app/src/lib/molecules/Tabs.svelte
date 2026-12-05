<script lang="ts" generics="T extends string">
  // Tab strip; the caller renders the selected panel.
  let {
    value = $bindable(),
    options,
    label,
  }: { value: T; options: { value: T; label: string }[]; label: string } = $props();
</script>

<div class="tabs" role="tablist" aria-label={label}>
  {#each options as option (option.value)}
    <button
      type="button"
      role="tab"
      aria-selected={value === option.value}
      class:selected={value === option.value}
      onclick={() => (value = option.value)}
    >
      {option.label}
    </button>
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    gap: var(--space-1);
    border-bottom: 1px solid var(--color-border);
  }
  button {
    margin-bottom: -1px;
    padding: var(--space-1) var(--space-3);
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--color-text-muted);
    font: inherit;
    font-size: var(--text-sm);
    cursor: pointer;
  }
  button:hover {
    color: var(--color-text);
  }
  .selected {
    border-bottom-color: var(--color-accent);
    color: var(--color-text);
  }
</style>
