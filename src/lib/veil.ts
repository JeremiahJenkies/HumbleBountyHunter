// How dark the frost has to be for text to stay readable on it, whatever colours shine through.
import { luminance, type Rgb } from "./colour";

/** Tint of the veil, and the faintest text used on it (white at this strength). */
const TINT: Rgb = [11, 8, 30];
const FAINTEST = 0.65;
/** The panes on a sheet add a little white of their own. */
const SHEEN = 0.045;
const over = (top: Rgb, a: number, under: Rgb): Rgb => under.map((v, i) => v + (top[i] - v) * a) as Rgb;

/** Contrast of the faintest text on `c` under a veil of strength `v`. */
export function contrastOn(c: Rgb, v: number): number {
  const bg = over([255, 255, 255], SHEEN, over(TINT, v, c));
  const a = luminance(over([255, 255, 255], FAINTEST, bg)), b = luminance(bg);
  return (a + 0.05) / (b + 0.05);
}

/** The lightest veil that keeps the faintest text at 4.5:1 on the brightest parts of a picture.
 *  `px` are RGBA bytes. */
export function veilFor(px: ArrayLike<number>): number {
  const all: { c: Rgb; l: number }[] = [];
  for (let i = 0; i < px.length; i += 4) { const c: Rgb = [px[i], px[i + 1], px[i + 2]]; all.push({ c, l: luminance(c) }); }
  if (!all.length) return 0.5;
  all.sort((a, b) => a.l - b.l);
  const bright = all[Math.floor((all.length - 1) * 0.99)].c;
  let v = 0.36;
  while (v < 0.86 && contrastOn(bright, v) < 4.5) v += 0.01;
  return Math.round(v * 100) / 100;
}
