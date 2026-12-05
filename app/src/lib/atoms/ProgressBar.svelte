<script lang="ts">
  // Drawn with `transform: scaleX`, never `width`, so an update repaints only the 4px bar.
  // No transition and no `will-change`: values arrive every 250 ms, and animating between
  // them kept the GPU compositing almost continuously, with one extra layer per row.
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
