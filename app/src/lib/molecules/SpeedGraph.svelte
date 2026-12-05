<script lang="ts">
  // Wide progress graph in the style of the Windows 11 copy dialog: the completed part is
  // shaded, speed is drawn over it as an area, and a line marks the current speed.
  import type { Point } from "../charts/speedHistory";

  let {
    points,
    progress,
    level,
    label,
  }: {
    /** `x`, `y` in 0..1. */
    points: Point[];
    /** Completed part (0..1), or `null` when the size is unknown. */
    progress: number | null;
    /** Current speed on the graph's scale (0..1). */
    level: number;
    /** e.g. "Hız: 9,8 MB/s". */
    label: string;
  } = $props();

  const W = 1000;
  const H = 100;
  const toX = (x: number) => x * W;
  const toY = (y: number) => H - Math.min(1, y) * (H - 4);

  const line = $derived(
    points
      .map((p, i) => `${i === 0 ? "M" : "L"}${toX(p.x).toFixed(1)},${toY(p.y).toFixed(1)}`)
      .join(""),
  );
  const area = $derived(
    points.length > 1
      ? `${line}L${toX(points[points.length - 1].x).toFixed(1)},${H}L${toX(points[0].x).toFixed(1)},${H}Z`
      : "",
  );
  const levelY = $derived(toY(level));
</script>

<div class="graph" role="img" aria-label={label}>
  <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-hidden="true">
    {#if progress !== null}
      <rect class="done" x="0" y="0" width={toX(progress)} height={H} />
    {/if}
    {#if area}<path class="area" d={area} />{/if}
    {#if line}<path class="line" d={line} />{/if}
    {#if points.length > 0}
      <line class="level" x1="0" x2={W} y1={levelY} y2={levelY} />
    {/if}
  </svg>
  <span class="label" style:top="{Math.max(0, Math.min(78, levelY - 18))}%">{label}</span>
</div>

<style>
  .graph {
    position: relative;
    height: 112px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg);
    overflow: hidden;
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .done {
    fill: var(--color-accent-soft);
  }
  .area {
    fill: var(--color-accent);
    opacity: 0.35;
  }
  .line {
    fill: none;
    stroke: var(--color-accent);
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  .level {
    stroke: var(--color-text);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
    opacity: 0.55;
  }
  .label {
    position: absolute;
    right: var(--space-2);
    padding: 0 var(--space-1);
    border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--color-bg) 80%, transparent);
    font-size: var(--text-sm);
    font-variant-numeric: tabular-nums;
    color: var(--color-text);
  }
</style>
