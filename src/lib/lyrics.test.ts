import { describe, expect, it } from "vitest";
import { currentLine } from "./lyrics";

describe("synced lyrics", () => {
  const lines = [10, 14.5, 20, 31].map((t, i) => ({ t, text: `line ${i}` }));
  it("finds the line being sung, a hair early", () => {
    expect(currentLine(lines, 0)).toBe(-1);
    expect(currentLine(lines, 9.9)).toBe(0);
    expect(currentLine(lines, 14.4)).toBe(1);
    expect(currentLine(lines, 25)).toBe(2);
    expect(currentLine(lines, 500)).toBe(3);
  });
});
