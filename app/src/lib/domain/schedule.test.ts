import { describe, expect, it } from "vitest";
import { EVERY_DAY, hasDay, toMinutes, toTime, toggleDay } from "./schedule";

describe("schedule helpers", () => {
  it("converts times", () => {
    expect(toMinutes("23:05")).toBe(23 * 60 + 5);
    expect(toTime(23 * 60 + 5)).toBe("23:05");
    expect(toTime(0)).toBe("00:00");
  });

  it("toggles weekdays", () => {
    const withoutSunday = toggleDay(EVERY_DAY, 6);
    expect(hasDay(withoutSunday, 6)).toBe(false);
    expect(hasDay(withoutSunday, 0)).toBe(true);
    expect(toggleDay(withoutSunday, 6)).toBe(EVERY_DAY);
  });
});
