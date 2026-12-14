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
  /** Set on user-made packs. */
  custom?: boolean;
  /** Built-in pack a custom pack was made from. */
  basedOn?: string;
}

export const PACK_CATEGORIES: string[] = data.categories;

/** The pack currently chosen and its intensity (recorded with each play for stats/Wrapped). */
export const usePackUi = create<{ packId: string | null; intensity: number }>(() => ({ packId: null, intensity: 1 }));
export const BUILTIN_PACKS: AudioPack[] = data.packs as AudioPack[];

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

// ---------------------------------------------------------------- playlist-linked sounds

export interface PlayContext { playlistId?: number }

type Hooks = {
  getParams: () => AudioParams;
  setParams: (p: Partial<AudioParams>) => void;
  linkFor: (playlistId: number) => AudioPack | null;
  notify: (msg: string) => void;
};
let hooks: Hooks | null = null;
let linked: { playlistId: number; saved: Partial<AudioParams> } | null = null;

export function registerPackHooks(h: Hooks) {
  hooks = h;
}

/** Apply a playlist's linked pack when it starts; restore the previous sound when leaving it. */
export function onPlayContext(ctx: PlayContext | null) {
  if (!hooks) return;
  const pack = ctx?.playlistId != null ? hooks.linkFor(ctx.playlistId) : null;
  if (pack && ctx?.playlistId != null) {
    if (linked?.playlistId === ctx.playlistId) return;
    const cur = hooks.getParams();
    const saved = linked?.saved ?? Object.fromEntries(PACK_KEYS.map((k) => [k, cur[k]]));
    linked = { playlistId: ctx.playlistId, saved };
    hooks.setParams(packParams(pack));
    usePackUi.setState({ packId: pack.id, intensity: 1 });
    hooks.notify(`Playlist sound: ${pack.name}`);
  } else if (linked) {
    hooks.setParams(linked.saved);
    linked = null;
  }
}
