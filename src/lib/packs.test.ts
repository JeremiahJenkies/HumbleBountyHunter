import { describe, expect, it } from "vitest";
import { activeEq, BUILTIN_PACKS, FX_DEFAULTS, matchPack, onPlayContext, packChange, registerPackHooks, usePackUi, PACK_BASE, PACK_CATEGORIES, packParams, snapshotPack } from "./packs";
import type { AudioPack, PlaylistLink } from "./packs";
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

const BASS = [6, 5, 4, 2, 0, 0, 0, 0, 0, 0];
const MINE = [0, 0, 1, 2, 3, 0, 0, 0, 0, 0];
const own = () => full({ eq: MINE, eqEnabled: true, eqParametric: false });

describe("packs with an equalizer", () => {
  const pack: AudioPack = { id: "c1", name: "Mine", category: "My packs", desc: "", params: { speed: 0.8 }, eq: BASS, custom: true };
  const plain = BUILTIN_PACKS.find((p) => p.id === "nightcore")!;
  it("applies the EQ with the pack and gives the listener's own back afterwards", () => {
    let p = { ...own(), ...packChange(pack, 1, own()) };
    expect(p.eq).toEqual(BASS);
    expect(matchPack(p, [pack])).toBe("c1");
    p = { ...p, ...packChange(pack, 0.5, p) };
    expect(p.eq[0]).toBe(3);
    p = { ...p, ...packChange(plain, 1, p) };
    expect(p.eq).toEqual(MINE);
  });
  it("keeps EQ edits made while the pack was on", () => {
    let p = { ...own(), ...packChange(pack, 1, own()) };
    p = { ...p, eq: [1, ...BASS.slice(1)] };
    p = { ...p, ...packChange(plain, 1, p) };
    expect(p.eq[0]).toBe(1);
  });
  it("only saves an EQ that is on and not flat", () => {
    expect(activeEq(own())).toEqual(MINE);
    expect(activeEq(full({ eq: MINE, eqEnabled: false }))).toBeNull();
    expect(activeEq(full({ eq: Array(10).fill(0), eqEnabled: true }))).toBeNull();
  });
});

describe("playlist sounds", () => {
  it("links speed, EQ and packs, and restores the previous sound and pack on leaving", () => {
    let p = { ...own(), speed: 1.1 };
    const slowed = BUILTIN_PACKS.find((x) => x.id === "slowed-reverb")!;
    const links: Record<number, PlaylistLink> = { 1: { speed: 0.9, eq: BASS, label: "a" }, 2: { pack: slowed, label: "b" } };
    registerPackHooks({ getParams: () => p, setParams: (x) => { p = { ...p, ...x }; }, linkFor: (id) => links[id] ?? null, notify: () => {} });
    usePackUi.setState({ packId: "nightcore", intensity: 1 });
    onPlayContext({ playlistId: 1 });
    expect([p.speed, p.eq]).toEqual([0.9, BASS]);
    onPlayContext({ playlistId: 2 });
    expect(p.speed).toBeCloseTo(0.8);
    expect(p.eq).toEqual(MINE);
    expect(usePackUi.getState().packId).toBe("slowed-reverb");
    onPlayContext(null);
    expect([p.speed, p.eq, p.reverbMix]).toEqual([1.1, MINE, 0]);
    expect(usePackUi.getState().packId).toBe("nightcore");
  });
});
