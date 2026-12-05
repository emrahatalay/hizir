<script lang="ts">
  import type { Snippet } from "svelte";

  type Tone = "neutral" | "accent" | "success" | "warning" | "danger";
  let { tone = "neutral", children }: { tone?: Tone; children: Snippet } = $props();
</script>

<span class="badge {tone}">{@render children()}</span>

<style>
  .badge {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-full);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    white-space: nowrap;
  }
  .neutral {
    background: var(--color-surface-hover);
    color: var(--color-text-muted);
  }
  .accent {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
  .success {
    background: var(--color-success-soft);
    color: var(--color-success);
  }
  .warning {
    background: var(--color-warning-soft);
    color: var(--color-warning);
  }
  .danger {
    background: var(--color-danger-soft);
    color: var(--color-danger);
  }
</style>
