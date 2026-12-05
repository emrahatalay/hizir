import { describe, expect, it } from "vitest";
import { SpeedHistory } from "./speedHistory";

describe("SpeedHistory", () => {
  it("plots speed against progress and fills skipped buckets", () => {
    const history = new SpeedHistory();
    history.add(0, 100);
    history.add(0.5, 200);
    const points = history.points();
    expect(points[0].x).toBe(0);
    expect(points[0].y).toBeCloseTo(100 / 230);
    expect(points.at(-1)?.x).toBe(0.5);
    expect(points.at(-1)?.y).toBeCloseTo(200 / 230);
    // Every bucket up to 50 % is drawn, the gap carrying the first speed.
    expect(points.length).toBe(82);
    expect(points[40].y).toBeCloseTo(100 / 230);
    expect(history.level(115)).toBeCloseTo(0.5);
  });

  it("scrolls recent samples when the size is unknown", () => {
    const history = new SpeedHistory();
    for (let i = 0; i < 200; i++) history.add(null, i);
    const points = history.points();
    expect(points.length).toBe(160);
    expect(points.at(-1)?.x).toBe(1);
  });

  it("ignores invalid speeds", () => {
    const history = new SpeedHistory();
    history.add(0.1, Number.NaN);
    history.add(0.1, -1);
    expect(history.points()).toEqual([]);
  });
});
