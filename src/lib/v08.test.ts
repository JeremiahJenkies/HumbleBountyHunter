import { describe, expect, it } from "vitest";
import { EMPTY_MIX, mixLength, place, toRender, type MixPart, type MixProject } from "./mix";
import { ramp, speedFor } from "./tempo";
import { contrastOn, veilFor } from "./veil";
import { boxBlur } from "./blur";
import { shortcutLabel } from "./platform";

const part = (key: string, secs: number, bpm: number | null = null, x: Partial<MixPart> = {}): MixPart =>
  ({ key, trackId: key.charCodeAt(0), title: key, artist: null, artwork: null, duration: 200, bpm, from: 10, to: 10 + secs, onTop: false, gain: 0, ...x });
const mix = (parts: MixPart[], x: Partial<MixProject> = {}): MixProject => ({ ...EMPTY_MIX, parts, ...x });

describe("tempo", () => {
  it("reaches a target the short way, like the backend", () => {
    expect(speedFor(120, 140)).toBe(1.167);
    expect(speedFor(70, 140)).toBe(1);
    expect(speedFor(174, 90)).toBe(1.034);
    expect(speedFor(null, 140)).toBeNull();
    expect(speedFor(120, 0)).toBeNull();
  });
  it("ramps between speeds and stops at the end", () => {
    expect([ramp(1, 2, -1), ramp(1, 2, 0.5), ramp(1, 2, 3)]).toEqual([1, 1.5, 2]);
  });
});

describe("mixer", () => {
  it("puts parts after each other with their overlap faded", () => {
    const p = place(mix([part("a", 20), part("b", 10), part("c", 30)], { overlap: 4 }));
    expect(p.map((x) => x.at)).toEqual([0, 16, 22]);
    expect(p[0].fadeOut).toBe(4);
    expect(p[1].fadeIn).toBe(4);
    expect(mixLength(p)).toBe(52);
  });
  it("keeps every part on one beat grid", () => {
    // 16 beats each, at 120 and 126 bpm.
    const p = place(mix([part("a", 8, 120), part("b", (16 * 60) / 126, 126), part("c", 8, 60)], { overlap: 3 }));
    expect(p[1].speed).toBeCloseTo(120 / 126, 2);
    expect(p[2].speed).toBe(1);
    for (const x of p) expect(Math.abs(x.at * 2 - Math.round(x.at * 2))).toBeLessThan(0.02);
  });
  it("layers parts on top of the one before, and follows the one below", () => {
    const p = place(mix([part("a", 20), part("b", 10, null, { onTop: true }), part("c", 10)], { overlap: 0 }));
    expect(p.map((x) => [x.at, x.lane])).toEqual([[0, 0], [0, 1], [20, 0]]);
  });
  it("never overlaps more than short parts can take", () => {
    const p = place(mix([part("a", 20), part("b", 2), part("c", 20)], { overlap: 12 }));
    for (let i = 1; i < p.length; i++) expect(p[i].at).toBeGreaterThan(p[i - 1].at);
    expect(p.every((x) => x.fadeIn + x.fadeOut <= x.secs + 0.1)).toBe(true);
  });
  it("sends the backend what the timeline shows", () => {
    const m = mix([part("a", 20, null, { gain: -3 })]);
    expect(toRender(m)[0]).toMatchObject({ from: 10, to: 30, at: 0, speed: 1, gainDb: -3 });
  });
});

describe("frost", () => {
  const scene = (...c: number[][]) => c.flatMap((x) => Array.from({ length: 50 }, () => [...x, 255]).flat());
  it("keeps text readable on any colours", () => {
    for (const c of [[255, 240, 90], [255, 255, 255], [90, 255, 220], [255, 120, 200], [40, 60, 220]]) {
      const v = veilFor(scene([20, 10, 50], c));
      expect(contrastOn(c as [number, number, number], v)).toBeGreaterThanOrEqual(4.45);
    }
  });
  it("stays light when the scene is dark", () => {
    expect(veilFor(scene([20, 10, 50], [40, 30, 90]))).toBe(0.36);
    expect(veilFor(scene([255, 240, 90]))).toBeGreaterThan(0.5);
  });
});

describe("Mac", () => {
  it("writes shortcuts the way each system does", () => {
    expect(shortcutLabel("Ctrl+Alt+Digit0", true)).toBe("⌃⌥0");
    expect(shortcutLabel("Ctrl+Alt+Right", true)).toBe("⌃⌥→");
    expect(shortcutLabel("Ctrl+Alt+KeyM", false)).toBe("Ctrl+Alt+M");
  });
  it("blurs without a canvas filter, keeping brightness and colour at soft edges", () => {
    const w = 41, h = 41, px = new Uint8ClampedArray(w * h * 4);
    for (let y = 14; y < 27; y++) for (let x = 14; x < 27; x++) px.set([200, 40, 120, 255], (y * w + x) * 4);
    const sum = () => { let n = 0; for (let i = 3; i < px.length; i += 4) n += px[i]; return n; };
    const before = sum();
    boxBlur(px, w, h, 3);
    expect(Math.abs(sum() / before - 1)).toBeLessThan(0.02);
    const edge = (20 * w + 11) * 4;
    expect(px[edge + 3]).toBeGreaterThan(20);
    expect(px[edge + 3]).toBeLessThan(200);
    expect(Math.abs(px[edge] - 200)).toBeLessThan(6); // not darkened by the emptiness next to it
    const mid = (20 * w + 20) * 4, left = (20 * w + 9) * 4, right = (20 * w + 31) * 4;
    expect(px[mid + 3]).toBeGreaterThan(px[edge + 3]);
    expect(Math.abs(px[left + 3] - px[right + 3])).toBeLessThanOrEqual(1);
  });
});
