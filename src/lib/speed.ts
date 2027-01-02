// The speed slider: a log scale with 1.00x in the middle, and gentle snap points.
export const SNAPS = [0.8, 0.85, 1, 1.15, 1.25];

/** Slider position −1…1 ↔ speed 0.5…2. */
export const toPos = (speed: number) => Math.log2(speed);
export const fromPos = (pos: number) => Math.pow(2, Math.max(-1, Math.min(1, pos)));

/** Nearest snap point if it is close enough, else the speed to two decimals. */
export function snap(speed: number, free = false): number {
  const near = free ? undefined : SNAPS.find((s) => Math.abs(toPos(speed) - toPos(s)) < 0.022);
  return near ?? Math.round(speed * 100) / 100;
}
