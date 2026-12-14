import { describe, expect, it } from "vitest";
import { period } from "./periods";

describe("periods", () => {
  const now = new Date(2026, 11, 14, 16, 0); // Mon 14 Dec 2026
  it("last complete week runs Monday to Monday", () => {
    const p = period("week", 1, now);
    expect(p.start).toEqual(new Date(2026, 11, 7));
    expect(p.end).toEqual(new Date(2026, 11, 14));
    expect(p.complete).toBe(true);
    expect(p.key).toBe("2026-W50");
  });
  it("current week is not complete", () => {
    expect(period("week", 0, now).complete).toBe(false);
  });
  it("months and years", () => {
    expect(period("month", 1, now).label).toBe("November 2026");
    expect(period("year", 1, now).key).toBe("2025");
    expect(period("year", 0, now).end).toEqual(new Date(2027, 0, 1));
  });
});
