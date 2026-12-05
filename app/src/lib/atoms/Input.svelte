<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  let {
    value = $bindable(""),
    invalid = false,
    ...rest
  }: { value?: string | number | null; invalid?: boolean } & Omit<
    HTMLInputAttributes,
    "value"
  > = $props();
</script>

<input class="input" class:invalid bind:value aria-invalid={invalid} {...rest} />

<style>
  .input {
    width: 100%;
    height: var(--control-height);
    padding: 0 var(--space-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    user-select: text;
    transition: border-color var(--duration-fast) var(--ease);
  }
  .input::placeholder {
    color: var(--color-text-subtle);
  }
  .input:hover {
    border-color: var(--color-border-strong);
  }
  .input:focus {
    border-color: var(--color-accent);
  }
  .invalid {
    border-color: var(--color-danger);
  }
</style>
