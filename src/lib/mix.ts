// A mix: parts of songs after, or on top of, each other. This works out where every part goes;
// the engine draws exactly that (`mixing.rs`).
import { speedFor } from "./tempo";

export interface MixPart {
  key: string;
  trackId: number;
  title: string;
  artist: string | null;
  artwork: string | null;
  /** Length of the whole song. */
  duration: number;
  bpm: number | null;
  /** The stretch that is used, in song seconds. */
  from: number;
  to: number;
  /** Starts together with the part before it instead of after it. */
  onTop: boolean;
  /** Volume change in dB. */
  gain: number;
}
export interface MixProject { name: string; parts: MixPart[]; matchBeats: boolean; keepPitch: boolean; overlap: number; bpm: number | null }
export interface Placed { part: MixPart; at: number; secs: number; speed: number; lane: number; fadeIn: number; fadeOut: number }

export const EMPTY_MIX: MixProject = { name: "My mix", parts: [], matchBeats: true, keepPitch: false, overlap: 4, bpm: null };

/** The tempo everything follows: the chosen one, or the first song's. */
export const mixBpm = (m: MixProject): number | null => m.bpm ?? m.parts.find((p) => p.bpm)?.bpm ?? null;

export function place(m: MixProject): Placed[] {
  const bpm = m.matchBeats ? mixBpm(m) : null;
  const beat = bpm ? 60 / bpm : 0;
  const out: Placed[] = [];
  let main: Placed | null = null; // the part others follow or sit on
  for (const part of m.parts) {
    const speed = (bpm && speedFor(part.bpm, bpm)) || 1;
    const secs = Math.max(0.25, (part.to - part.from) / speed);
    if (part.onTop && main) {
      const layer = out.filter((p) => p.at === main!.at).length;
      out.push({ part, at: main.at, secs, speed, lane: layer, fadeIn: 0.02, fadeOut: 0.3 });
      continue;
    }
    let over = main ? Math.min(m.overlap, main.secs * 0.5, secs * 0.5) : 0;
    // Overlap by whole beats, so the beats of both songs fall together.
    if (beat && over > 0) over = Math.max(1, Math.round(over / beat)) * beat;
    if (main && over > Math.min(main.secs, secs) * 0.75) over = 0;
    const p: Placed = { part, at: main ? main.at + main.secs - over : 0, secs, speed, lane: 0, fadeIn: main ? over : 0.02, fadeOut: 0.3 };
    if (main) main.fadeOut = Math.max(0.02, over);
    out.push(p);
    main = p;
  }
  return out;
}

export const mixLength = (p: Placed[]): number => p.reduce((n, x) => Math.max(n, x.at + x.secs), 0);

/** What the backend needs to draw it. */
export const toRender = (m: MixProject, placed = place(m)) =>
  placed.map((p) => ({ trackId: p.part.trackId, from: p.part.from, to: p.part.to, speed: p.speed, keepPitch: m.keepPitch, gainDb: p.part.gain, at: p.at, fadeIn: p.fadeIn, fadeOut: p.fadeOut }));
