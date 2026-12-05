import { describe, expect, it } from "vitest";
import { layoutSegments } from "./segments";

describe("layoutSegments", () => {
  it("maps parts to fractions of the file", () => {
    const layout = layoutSegments(
      [
        { start: 0, head: 25, end: 50, active: true },
        { start: 50, head: 50, end: 100, active: false },
      ],
      100,
    );
    expect(layout.missing).toEqual([
      { from: 0.25, to: 0.5 },
      { from: 0.5, to: 1 },
    ]);
    expect(layout.progress).toEqual([{ from: 0, to: 0.25, active: true }]);
    expect(layout.heads).toEqual([0.25]);
    expect(layout.starts).toEqual([0, 0.5]);
  });

  it("draws nothing when the size is unknown", () => {
    expect(layoutSegments([{ start: 0, head: 1, end: 2, active: true }], null).missing).toEqual([]);
  });
});
