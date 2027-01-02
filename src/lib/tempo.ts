// Tempo sums shared by "Match my speed" and the mixer. Same rules as `mixing.rs`.

/** Speed that brings `bpm` to `target`. Half and double time count as the same tempo, so a
 *  70 bpm song isn't played twice as fast to reach 140. Null when the tempo isn't known. */
export function speedFor(bpm: number | null | undefined, target: number): number | null {
  if (!bpm || bpm <= 30 || target <= 30) return null;
  const l = Math.log2(target / bpm);
  return Math.round(2 ** (l - Math.round(l)) * 1000) / 1000;
}

/** Steps of a speed change that takes `secs`, for songs that drift to their own tempo. */
export function ramp(from: number, to: number, t: number): number {
  return from + (to - from) * Math.min(1, Math.max(0, t));
}
