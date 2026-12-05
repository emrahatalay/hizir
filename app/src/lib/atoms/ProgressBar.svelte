<script lang="ts">
  // Animated with `transform: scaleX`, never `width`, so updates stay on the compositor.
  type Tone = "accent" | "success" | "warning" | "danger" | "muted";
  let { value, tone = "accent", label }: { value: number; tone?: Tone; label?: string } = $props();
</script>

<div
  class="track"
  role="progressbar"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={Math.round(value * 100)}
>
  <div class="fill {tone}" style:transform="scaleX({value})"></div>
</div>

<style>
  .track {
    height: 4px;
    border-radius: var(--radius-full);
    background: var(--color-track);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    transform-origin: left center;
    border-radius: inherit;
    transition: transform var(--duration-medium) linear;
    will-change: transform;
  }
  .accent {
    background: var(--color-accent);
  }
  .success {
    background: var(--color-success);
  }
  .warning {
    background: var(--color-warning);
  }
  .danger {
    background: var(--color-danger);
  }
  .muted {
    background: var(--color-text-subtle);
  }
</style>
