import { describe, expect, it } from "vitest";
import { formatBytes, formatDuration, progressRatio } from "./format";

describe("format", () => {
  it("formats bytes with binary units", () => {
    expect(formatBytes(0, "en")).toBe("0 B");
    expect(formatBytes(1536, "en")).toBe("1.5 KB");
    expect(formatBytes(1024 ** 3 * 150, "en")).toBe("150 GB");
    expect(formatBytes(1536, "tr")).toBe("1,5 KB");
  });

  it("formats durations", () => {
    expect(formatDuration(9)).toBe("9 s");
    expect(formatDuration(309)).toBe("5:09");
    expect(formatDuration(3909)).toBe("1:05:09");
    expect(formatDuration(-1)).toBe("–");
  });

  it("clamps progress", () => {
    expect(progressRatio(50, 100)).toBe(0.5);
    expect(progressRatio(150, 100)).toBe(1);
    expect(progressRatio(10, null)).toBe(0);
  });
});
