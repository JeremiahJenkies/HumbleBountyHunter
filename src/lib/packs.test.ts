import { describe, expect, it } from "vitest";
import { BUILTIN_PACKS, FX_DEFAULTS, matchPack, PACK_BASE, PACK_CATEGORIES, packParams, snapshotPack } from "./packs";
import type { AudioParams } from "./api";

const REQUIRED = [
  "Slowed + Reverb", "Super Slowed", "Dreamcore", "Nostalgia", "Atmospheric", "Vaporwave", "Dark Ambient",
  "Sped Up", "Nightcore", "Hyperpop", "Phonk Edit", "Brazilian Funk", "Hardtekk", "High Energy",
  "8D Spatial", "Vinyl / Tape", "Glitch Edit", "Tape Stop", "Reverse", "Cinematic", "Echo Chamber",
  "Deep Bass", "Vocal Focus", "Studio Clarity", "Wide Stereo", "Warm Sound", "Bright Sound",
];

const full = (p: Partial<AudioParams>) => ({ ...PACK_BASE, volume: 1, eq: [], ...p }) as unknown as AudioParams;

describe("audio packs", () => {
  it("ships every requested pack plus at least 20 more", () => {
    const names = BUILTIN_PACKS.map((p) => p.name);
    for (const n of REQUIRED) expect(names).toContain(n);
    expect(BUILTIN_PACKS.length).toBeGreaterThanOrEqual(REQUIRED.length + 20);
    for (const p of BUILTIN_PACKS) expect(PACK_CATEGORIES).toContain(p.category);
  });
  it("only uses known parameters", () => {
    for (const p of BUILTIN_PACKS) for (const k of Object.keys(p.params)) expect(k in PACK_BASE, `${p.id}.${k}`).toBe(true);
  });
  it("intensity 0 is the original sound and 1 is the pack", () => {
    const pack = BUILTIN_PACKS.find((p) => p.id === "slowed-reverb")!;
    expect(packParams(pack, 0).speed).toBe(1);
    expect(packParams(pack, 0).reverbMix).toBe(0);
    expect(packParams(pack, 1).speed).toBeCloseTo(0.8);
    const half = packParams(pack, 0.5);
    expect(half.speed!).toBeGreaterThan(0.8);
    expect(half.speed!).toBeLessThan(1);
  });
  it("resets effects from a previous pack", () => {
    const glitch = BUILTIN_PACKS.find((p) => p.id === "glitch-edit")!;
    const sped = BUILTIN_PACKS.find((p) => p.id === "sped-up")!;
    const after = { ...packParams(glitch), ...packParams(sped) };
    expect(after.glitchRate).toBe(FX_DEFAULTS.glitchRate);
  });
  it("recognises the active pack and snapshots edits", () => {
    const pack = BUILTIN_PACKS.find((p) => p.id === "phonk-edit")!;
    const params = full(packParams(pack));
    expect(matchPack(params, BUILTIN_PACKS)).toBe("phonk-edit");
    const edited = { ...params, bassDb: 2 };
    expect(matchPack(edited, BUILTIN_PACKS)).toBeNull();
    expect(snapshotPack(edited).bassDb).toBe(2);
    expect(snapshotPack(full({}))).toEqual({});
  });
});
