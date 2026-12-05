<script lang="ts" generics="T extends string">
  let {
    value = $bindable(),
    options,
    label,
  }: { value: T; options: { value: T; label: string }[]; label?: string } = $props();
</script>

<select class="select" bind:value aria-label={label}>
  {#each options as option (option.value)}
    <option value={option.value}>{option.label}</option>
  {/each}
</select>

<style>
  .select {
    height: var(--control-height);
    padding: 0 var(--space-6) 0 var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    cursor: pointer;
  }
  .select:hover {
    border-color: var(--color-border-strong);
  }
</style>
