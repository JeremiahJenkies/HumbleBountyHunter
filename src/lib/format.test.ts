import { describe, expect, it } from "vitest";
import { clampSpeed, fmtTime, shuffleOrder, stepSpeed, SPEED_PRESETS } from "./format";

describe("format helpers", () => {
  it("formats times", () => {
    expect(fmtTime(0)).toBe("0:00");
    expect(fmtTime(65.9)).toBe("1:05");
    expect(fmtTime(3725)).toBe("1:02:05");
    expect(fmtTime(NaN)).toBe("0:00");
  });

  it("steps through every speed preset", () => {
    let s = 0.5;
    const seen = [s];
    while (s < 2) {
      s = stepSpeed(s, true);
      seen.push(s);
    }
    expect(seen).toEqual(SPEED_PRESETS);
    expect(stepSpeed(2, true)).toBe(2);
    expect(stepSpeed(0.5, false)).toBe(0.5);
    expect(stepSpeed(1.12, false)).toBe(1.1);
  });

  it("clamps custom speeds", () => {
    expect(clampSpeed(3)).toBe(2);
    expect(clampSpeed(0.1)).toBe(0.5);
    expect(clampSpeed(1.234)).toBe(1.23);
    expect(clampSpeed(NaN)).toBe(1);
  });

  it("shuffles as a permutation with the current track first", () => {
    const o = shuffleOrder(50, 7, 12345);
    expect(o[0]).toBe(7);
    expect([...o].sort((a, b) => a - b)).toEqual(Array.from({ length: 50 }, (_, i) => i));
  });
});
