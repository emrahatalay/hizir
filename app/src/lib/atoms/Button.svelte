<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  type Variant = "primary" | "secondary" | "ghost" | "danger";
  let {
    variant = "secondary",
    icon,
    label,
    iconOnly = false,
    type = "button",
    disabled = false,
    onclick,
    children,
  }: {
    variant?: Variant;
    icon?: IconName;
    /** Accessible name; also the tooltip for icon-only buttons. */
    label?: string;
    iconOnly?: boolean;
    type?: "button" | "submit";
    disabled?: boolean;
    onclick?: (event: MouseEvent) => void;
    children?: Snippet;
  } = $props();
</script>

<button
  class="button {variant}"
  class:icon-only={iconOnly}
  {type}
  {disabled}
  aria-label={iconOnly ? label : undefined}
  title={iconOnly ? label : undefined}
  {onclick}
>
  {#if icon}<Icon name={icon} />{/if}
  {#if !iconOnly}{#if children}{@render children()}{:else}{label}{/if}{/if}
</button>

<style>
  .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    height: var(--control-height);
    padding: 0 var(--space-3);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    font-size: var(--text-md);
    font-weight: var(--weight-medium);
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color var(--duration-fast) var(--ease),
      border-color var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }
  .button:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .icon-only {
    width: 30px;
    padding: 0;
  }
  .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-accent-hover);
  }
  .secondary {
    background: var(--color-surface);
    border-color: var(--color-border);
    box-shadow: var(--shadow-sm);
  }
  .secondary:hover:not(:disabled) {
    background: var(--color-surface-hover);
    border-color: var(--color-border-strong);
  }
  .ghost {
    background: transparent;
    color: var(--color-text-muted);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .danger {
    background: transparent;
    color: var(--color-danger);
  }
  .danger:hover:not(:disabled) {
    background: var(--color-danger-soft);
  }
</style>
