<script lang="ts">
  // IDM style bar: where each connection started and how far it got. Completed bytes are
  // filled, missing ones show the track, and each live connection has a marker at its head.
  import type { SegmentView } from "../api/bindings/SegmentView";
  import { layoutSegments } from "../charts/segments";

  let {
    segments,
    size,
    complete = false,
    label,
  }: { segments: SegmentView[]; size: number | null; complete?: boolean; label: string } = $props();

  const layout = $derived(complete ? null : layoutSegments(segments, size));
  const pct = (fraction: number) => `${(fraction * 100).toFixed(3)}%`;
</script>

<div class="bar" role="img" aria-label={label}>
  {#if layout}
    {#each layout.missing as span, index (index)}
      <span class="missing" style:left={pct(span.from)} style:width={pct(span.to - span.from)}
      ></span>
    {/each}
    {#each layout.progress as span, index (index)}
      <span
        class="progress"
        class:active={span.active}
        style:left={pct(span.from)}
        style:width={pct(span.to - span.from)}
      ></span>
    {/each}
    {#each layout.starts as start, index (index)}
      <span class="start" style:left={pct(start)}></span>
    {/each}
    {#each layout.heads as head, index (index)}
      <span class="head" style:left={pct(head)}></span>
    {/each}
  {/if}
</div>

<style>
  .bar {
    position: relative;
    height: 14px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-accent);
    opacity: 0.95;
    overflow: hidden;
  }
  .bar > span {
    position: absolute;
    top: 0;
    bottom: 0;
  }
  .missing {
    background: var(--color-track);
  }
  .progress {
    background: var(--color-accent-soft);
  }
  .progress.active {
    background: var(--color-accent);
    opacity: 0.7;
  }
  .start {
    width: 1px;
    background: var(--color-border-strong);
  }
  .head {
    width: 3px;
    margin-left: -1px;
    background: var(--color-text);
  }
</style>
