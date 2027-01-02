// Audio Packs: named combinations of speed, pitch, tone and effects. Built-ins live in
// audio-packs.json (shared with the Rust engine tests, so every shipped pack is tested to change
// the audio). All processing happens in the Rust engine; a pack is only a set of parameter values.
import { create } from "zustand";
import data from "./audio-packs.json";
import type { AudioParams } from "./api";

export interface AudioPack {
  id: string;
  name: string;
  category: string;
  desc: string;
  params: Partial<Record<keyof AudioParams, number | boolean>>;
  /** 10-band graphic EQ that belongs to this sound. Without it the listener's own EQ is kept. */
  eq?: number[];
  /** Set on user-made packs. */
  custom?: boolean;
  /** Built-in pack a custom pack was made from. */
  basedOn?: string;
}

export const PACK_CATEGORIES: string[] = data.categories;

/** The pack currently chosen and its intensity (recorded with each play for stats/Wrapped). */
export const usePackUi = create<{ packId: string | null; intensity: number }>(() => ({ packId: null, intensity: 1 }));
export const BUILTIN_PACKS: AudioPack[] = data.packs as AudioPack[];

/** Packs that are the same idea at different strengths: one card with a strength slider. */
export const PACK_FAMILIES: { name: string; desc: string; steps: [string, string][] }[] = [
  { name: "Slowed + Reverb", desc: "The classic slowed edit, from gentle to barely moving", steps: [["slowed-reverb", "0.80x"], ["super-slowed", "0.62x"], ["extra-slowed", "0.55x"]] },
  { name: "Sped Up", desc: "Pitch rises with the speed: sped up, Nightcore and beyond", steps: [["sped-up", "1.20x"], ["nightcore", "1.30x"], ["hyper-nightcore", "1.45x"], ["super-sped", "1.50x"]] },
  { name: "Slowed + Bass", desc: "Slowed with a heavy low end", steps: [["slowed-bass", "Bass"], ["slowed-reverb-bass", "+ Reverb"], ["slowed-8d-bass", "+ 8D"]] },
  { name: "Bass Boost", desc: "Deeper and louder low end, kept clean by the limiter", steps: [["deep-bass", "Deep"], ["bass-boosted", "Boosted"]] },
  { name: "Deep Voice", desc: "Same speed, lower pitch", steps: [["deep-voice", "Deep"], ["demon-voice", "Demon"]] },
  { name: "High Voice", desc: "Same speed, higher pitch", steps: [["high-voice", "High"], ["chipmunk", "Chipmunk"]] },
];

/** Creative-effect defaults (everything off). Mirrors `FX` in engine/src/params.rs. */
export const FX_DEFAULTS = {
  delayMs: 350, delayFeedback: 0.35, delayMix: 0, delayPingPong: 0, satDrive: 0, satMix: 1, width: 1,
  modKind: 0, modRate: 0.8, modDepth: 0.5, modMix: 0.5, wow: 0, vinylNoise: 0, reverseMix: 0, reverseMs: 600,
  glitchRate: 0, glitchMs: 120, tapeStopOnPause: 0, tapeStopSecs: 0.9,
} satisfies Partial<AudioParams>;

/** Every value a pack resets before applying its own (EQ bands, volume and Original Audio are kept). */
export const PACK_BASE: Partial<AudioParams> = {
  speed: 1, semitones: 0, preservePitch: true, reverbMix: 0, reverbSize: 0.5, bassDb: 0, trebleDb: 0,
  autopanRate: 0, autopanDepth: 1, lowpassHz: 20000, highpassHz: 20, ...FX_DEFAULTS,
};
export const PACK_KEYS = Object.keys(PACK_BASE) as (keyof AudioParams)[];

/** Values that scale on a log curve with intensity. */
const LOG_KEYS = new Set(["speed", "lowpassHz", "highpassHz"]);
/** Switches/choices that are simply on when intensity > 0. */
const STEP_KEYS = new Set(["preservePitch", "modKind", "delayPingPong", "tapeStopOnPause", "delayMs", "reverseMs", "glitchMs", "modRate", "tapeStopSecs", "reverbSize", "autopanDepth"]);

/**
 * The parameters for `pack` at `intensity` (0 = original sound, 1 = the pack as designed,
 * up to 1.5 = exaggerated). Every value is clamped by the engine anyway.
 */
export function packParams(pack: AudioPack, intensity = 1): Partial<AudioParams> {
  const out: Record<string, unknown> = { ...PACK_BASE };
  for (const [k, v] of Object.entries(pack.params)) {
    const base = (PACK_BASE as Record<string, unknown>)[k];
    if (typeof v !== "number" || typeof base !== "number" || STEP_KEYS.has(k)) {
      out[k] = intensity > 0 ? v : base;
    } else if (LOG_KEYS.has(k)) {
      out[k] = base * Math.pow(v / base, intensity);
    } else {
      out[k] = base + (v - base) * intensity;
    }
  }
  return out as Partial<AudioParams>;
}

/** The current sound as pack parameters (for saving a custom pack). */
export function snapshotPack(params: AudioParams): AudioPack["params"] {
  const out: AudioPack["params"] = {};
  for (const k of PACK_KEYS) {
    const v = params[k] as number | boolean;
    const base = PACK_BASE[k] as number | boolean;
    if (typeof v === "number" ? Math.abs(v - (base as number)) > 1e-3 : v !== base) out[k] = v;
  }
  return out;
}

/** Which pack (if any) the current sound matches at full intensity. */
export function matchPack(params: AudioParams, packs: AudioPack[]): string | null {
  for (const pack of packs) {
    if (pack.eq && !sameEq(params, pack.eq)) continue;
    const want = packParams(pack, 1) as Record<string, unknown>;
    const ok = PACK_KEYS.every((k) => {
      const a = (params as unknown as Record<string, unknown>)[k];
      const b = want[k];
      return typeof b === "number" ? Math.abs((a as number) - b) < Math.max(0.011, Math.abs(b) * 0.002) : a === b;
    });
    if (ok) return pack.id;
  }
  return null;
}

// ---------------------------------------------------------------- equaliser in packs

const EQ_KEYS = ["eq", "eqEnabled", "eqParametric"] as const;
type EqState = Pick<AudioParams, (typeof EQ_KEYS)[number]>;
const eqOf = (p: AudioParams): EqState => ({ eq: p.eq, eqEnabled: p.eqEnabled, eqParametric: p.eqParametric });
const sameBands = (a: number[], b: number[]) => a.length === b.length && a.every((x, i) => Math.abs(x - b[i]) < 0.05);
const sameEq = (p: AudioParams, bands: number[]) => p.eqEnabled && !p.eqParametric && sameBands(p.eq, bands);
const graphicEq = (bands: number[]): EqState => ({ eq: bands, eqEnabled: true, eqParametric: false });

/** The graphic EQ in use, or null when it is off, flat or parametric (used when saving sounds). */
export function activeEq(p: AudioParams): number[] | null {
  return p.eqEnabled && !p.eqParametric && p.eq.some((v) => Math.abs(v) >= 0.05) ? [...p.eq] : null;
}

/** Small state kept across restarts and tray-only mode, so the listener's own sound always comes back. */
function kept<T>(key: string) {
  let mem: T | null = null;
  try { mem = JSON.parse(localStorage.getItem(key) ?? "null"); } catch { /* not available: memory only */ }
  return {
    get: () => mem,
    set(v: T | null) {
      mem = v;
      try { if (v) localStorage.setItem(key, JSON.stringify(v)); else localStorage.removeItem(key); } catch { /* memory only */ }
    },
  };
}

/** The listener's own EQ while a pack's EQ is in use. */
const ownEq = kept<{ own: EqState; applied: number[] }>("hbh.ownEq");

/** Put the listener's own EQ back, unless they have changed the pack's EQ since. */
function restoreEq(cur: AudioParams): Partial<AudioParams> {
  const o = ownEq.get();
  ownEq.set(null);
  return o && sameEq(cur, o.applied) ? o.own : {};
}

/** Everything to set when `pack` replaces the current sound `cur`, including its EQ if it has one. */
export function packChange(pack: AudioPack, intensity: number, cur: AudioParams): Partial<AudioParams> {
  const change = { ...packParams(pack, intensity), ...restoreEq(cur) };
  if (!pack.eq) return change;
  const applied = pack.eq.map((v) => Math.max(-12, Math.min(12, v * intensity)));
  ownEq.set({ own: eqOf({ ...cur, ...change }), applied });
  return { ...change, ...graphicEq(applied) };
}

// ---------------------------------------------------------------- playlist-linked sounds

export interface PlayContext { playlistId?: number }
/** What a playlist can be linked to. Speed and EQ override the pack's. */
export interface PlaylistLink { pack?: AudioPack | null; eq?: number[] | null; speed?: number | null; label: string }

type Hooks = {
  getParams: () => AudioParams;
  setParams: (p: Partial<AudioParams>) => void;
  linkFor: (playlistId: number) => PlaylistLink | null;
  notify: (msg: string) => void;
  /** A playlist's own sound came on or went off. */
  onLinked?: (on: boolean) => void;
};
type PackChoice = { packId: string | null; intensity: number };
let hooks: Hooks | null = null;
const linked = kept<{ playlistId: number; saved: Partial<AudioParams>; pack: PackChoice }>("hbh.playlistSound");

/** Is a playlist's linked sound on right now? */
export const playlistSoundOn = () => linked.get() != null;

export function registerPackHooks(h: Hooks) {
  hooks = h;
}

/** Apply a playlist's linked sound when it starts; restore the previous sound when leaving it. */
export function onPlayContext(ctx: PlayContext | null) {
  if (!hooks) return;
  const was = linked.get();
  const link = ctx?.playlistId != null ? hooks.linkFor(ctx.playlistId) : null;
  if (link && was?.playlistId === ctx!.playlistId) return;
  if (!link && !was) return;

  // Start from the sound the listener had before any linked playlist.
  const now = hooks.getParams();
  const undo: Partial<AudioParams> = was ? { ...restoreEq(now), ...was.saved } : {};
  const base = { ...now, ...undo };
  const choice = was?.pack ?? { ...usePackUi.getState() };
  if (!link) {
    linked.set(null);
    hooks.onLinked?.(false);
    hooks.setParams(undo);
    usePackUi.setState(choice);
    return;
  }
  const change: Partial<AudioParams> = {
    ...undo,
    ...(link.pack ? packParams(link.pack) : {}),
    ...(link.speed != null ? { speed: link.speed } : {}),
  };
  const eq = link.eq ?? link.pack?.eq;
  if (eq) Object.assign(change, graphicEq(eq));
  const saved = Object.fromEntries([...PACK_KEYS, ...(eq ? EQ_KEYS : [])].map((k) => [k, base[k]]));
  linked.set({ playlistId: ctx!.playlistId!, saved, pack: choice });
  hooks.onLinked?.(true);
  hooks.setParams(change);
  usePackUi.setState(link.pack ? { packId: link.pack.id, intensity: 1 } : choice);
  hooks.notify(`Playlist sound: ${link.label}`);
}
