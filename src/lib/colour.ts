// Cover colours as accents: kept vivid enough to see and dark enough for white text on top.
export type Rgb = [number, number, number];

function toHsl([r, g, b]: Rgb): Rgb {
  const [x, y, z] = [r / 255, g / 255, b / 255];
  const max = Math.max(x, y, z), min = Math.min(x, y, z), d = max - min, l = (max + min) / 2;
  if (!d) return [0, 0, l];
  const h = max === x ? ((y - z) / d + 6) % 6 : max === y ? (z - x) / d + 2 : (x - y) / d + 4;
  return [h * 60, d / (1 - Math.abs(2 * l - 1)), l];
}
function toRgb(h: number, s: number, l: number): Rgb {
  const f = (n: number) => { const k = (n + h / 30) % 12; return Math.round(255 * (l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1)))); };
  return [f(0), f(8), f(4)];
}
export function luminance(c: Rgb): number {
  const f = (v: number) => { const x = v / 255; return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4); };
  return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]);
}

/** [accent, accent2] from a cover, or null for covers without colour. */
export function accentsFrom(primary: Rgb, secondary: Rgb): [Rgb, Rgb] | null {
  const a = toHsl(primary);
  if (a[1] < 0.18) return null;
  const b = toHsl(secondary);
  const fit = (h: number, s: number, target: number): Rgb => {
    let l = 0.62;
    const sat = Math.min(0.85, Math.max(0.55, s));
    // Yellows and greens look far brighter than blues at the same lightness.
    while (l > 0.25 && luminance(toRgb(h, sat, l)) > target) l -= 0.01;
    return toRgb(h, sat, l);
  };
  const h2 = b[1] < 0.18 ? (a[0] + 40) % 360 : b[0];
  return [fit(a[0], a[1], 0.2), fit(h2, b[1], 0.34)];
}
