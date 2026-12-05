// Speed samples for the progress window's graph, Windows 11 copy-dialog style: the x axis is
// progress (0..1) when the size is known, so the graph fills from left to right as the file
// completes; with an unknown size it scrolls over the most recent samples instead.

const BUCKETS = 160;

export type Point = { x: number; y: number };

export class SpeedHistory {
  /** Latest speed seen in each progress bucket. */
  #byProgress: (number | undefined)[] = Array.from({ length: BUCKETS });
  #recent: number[] = [];
  #ratio: number | null = null;
  /** Highest speed seen, for the y scale. */
  max = 0;

  add(ratio: number | null, speed: number): void {
    if (!Number.isFinite(speed) || speed < 0) return;
    this.max = Math.max(this.max, speed);
    this.#ratio = ratio;
    if (ratio === null) {
      this.#recent.push(speed);
      if (this.#recent.length > BUCKETS) this.#recent.shift();
      return;
    }
    const bucket = Math.min(BUCKETS - 1, Math.max(0, Math.floor(ratio * BUCKETS)));
    this.#byProgress[bucket] = speed;
  }

  /** Points with `x` and `y` in 0..1 (`y` relative to a scale a bit above the peak). */
  points(): Point[] {
    const scale = this.max * 1.15 || 1;
    if (this.#ratio === null) {
      const count = this.#recent.length;
      return this.#recent.map((speed, index) => ({
        x: count < 2 ? 1 : index / (BUCKETS - 1),
        y: speed / scale,
      }));
    }
    const last = Math.min(BUCKETS - 1, Math.floor(this.#ratio * BUCKETS));
    const points: Point[] = [];
    let carried: number | undefined;
    for (let bucket = 0; bucket <= last; bucket++) {
      // Buckets passed between two samples (a fast tick) repeat the previous speed.
      carried = this.#byProgress[bucket] ?? carried;
      if (carried !== undefined) points.push({ x: bucket / BUCKETS, y: carried / scale });
    }
    if (points.length > 0) points.push({ x: this.#ratio, y: points[points.length - 1].y });
    return points;
  }

  /** Where the current speed sits on the same scale (0..1). */
  level(speed: number): number {
    return Math.min(1, speed / (this.max * 1.15 || 1));
  }
}
