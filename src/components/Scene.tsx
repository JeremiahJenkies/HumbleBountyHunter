// The scene behind the glass: glossy orbs in the colours of the song that is playing. It is drawn
// once, sharp for the window and blurred for the panels, which show the blurred copy at the very
// same place. That is what frosted glass does, without a live blur on any frame.
import { useEffect, useRef } from "react";
import { drawBlurred } from "../lib/blur";
import { veilFor } from "../lib/veil";

export type Triplet = string; // "r g b"
interface Orb { x: number; y: number; r: number; c: 0 | 1 | 2; soft?: number }

// Positions in parts of the window, so the gaps between the panels always show some of them.
const ORBS: Orb[] = [
  { x: 0.02, y: 0.3, r: 0.17, c: 0 },
  { x: 0.985, y: 0.08, r: 0.2, c: 1 },
  { x: 0.64, y: 0.02, r: 0.085, c: 2, soft: 5 },
  { x: 0.33, y: 0.97, r: 0.19, c: 1 },
  { x: 0.99, y: 0.86, r: 0.15, c: 2 },
  { x: 0.185, y: 0.72, r: 0.07, c: 2 },
  { x: 0.72, y: 0.55, r: 0.16, c: 0, soft: 10 },
  { x: 0.46, y: 0.33, r: 0.1, c: 1, soft: 14 },
];

const rgb = (t: Triplet) => t.split(" ").map(Number);
const mix = (a: number[], b: number[], k: number) => a.map((v, i) => Math.round(v + (b[i] - v) * k));
const css = (c: number[], a = 1) => `rgb(${c.join(" ")} / ${a})`;
/** Turn a colour around the wheel a little, for the orbs that are neither accent. */
function turn(c: number[], deg: number): number[] {
  const a = (deg * Math.PI) / 180, cos = Math.cos(a), sin = Math.sin(a), k = (1 - cos) / 3, s = Math.sqrt(1 / 3) * sin;
  const m = [[cos + k, k - s, k + s], [k + s, cos + k, k - s], [k - s, k + s, cos + k]];
  return m.map((r) => Math.round(Math.min(255, Math.max(0, r[0] * c[0] + r[1] * c[1] + r[2] * c[2]))));
}

function paint(ctx: CanvasRenderingContext2D, W: number, H: number, colours: number[][], bg: string) {
  const [a, b] = colours, night = [14, 8, 40];
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, W, H);
  const wash = ctx.createLinearGradient(0, 0, W, H);
  wash.addColorStop(0, css(mix(a, night, 0.45), 0.85));
  wash.addColorStop(0.5, css(mix(mix(a, b, 0.5), night, 0.68), 0.9));
  wash.addColorStop(1, css(mix(b, night, 0.5), 0.85));
  ctx.fillStyle = wash;
  ctx.fillRect(0, 0, W, H);
  const unit = Math.min(W, H * 1.6);
  for (const o of ORBS) {
    const x = o.x * W, y = o.y * H, r = o.r * unit, c = colours[o.c], d = colours[(o.c + 1) % 3];
    if (!o.soft) { orb(ctx, x, y, r, c, d); continue; }
    // Out of focus: drawn small on its own, blurred, and put back at full size.
    const t = document.createElement("canvas"), S = 180, k = S / (r * 3);
    t.width = t.height = S;
    const m = document.createElement("canvas");
    m.width = m.height = S;
    orb(m.getContext("2d")!, S / 2, S / 2, r * k, c, d);
    drawBlurred(t.getContext("2d", { willReadFrequently: true })!, m, 0, 0, S, S, Math.max(1, ((o.soft * unit) / 1300) * k));
    ctx.drawImage(t, x - r * 1.5, y - r * 1.5, r * 3, r * 3);
  }
}

function orb(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, c: number[], d: number[]) {
  const white = [255, 255, 255], night = [14, 8, 40];
  // Body: lit from the top left, running into the next colour at the far side.
  const g = ctx.createRadialGradient(x - r * 0.38, y - r * 0.42, r * 0.05, x, y, r);
  g.addColorStop(0, css(mix(c, white, 0.62)));
  g.addColorStop(0.3, css(mix(c, white, 0.14)));
  g.addColorStop(0.68, css(mix(c, d, 0.5)));
  g.addColorStop(1, css(mix(d, night, 0.3)));
  ctx.fillStyle = g;
  ctx.beginPath(); ctx.arc(x, y, r, 0, 7); ctx.fill();
  // Light coming round the lower edge, and the shine on top.
  const rim = ctx.createRadialGradient(x - r * 0.12, y - r * 0.14, r * 0.8, x, y, r);
  rim.addColorStop(0, css(white, 0));
  rim.addColorStop(1, css(mix(d, white, 0.55), 0.6));
  ctx.fillStyle = rim;
  ctx.beginPath(); ctx.arc(x, y, r, 0, 7); ctx.fill();
  ctx.save();
  ctx.translate(x - r * 0.36, y - r * 0.52); ctx.rotate(-0.62); ctx.scale(1, 0.48);
  const shine = ctx.createRadialGradient(0, 0, 0, 0, 0, r * 0.42);
  shine.addColorStop(0, css(white, 0.8)); shine.addColorStop(1, css(white, 0));
  ctx.fillStyle = shine;
  ctx.beginPath(); ctx.arc(0, 0, r * 0.42, 0, 7); ctx.fill();
  ctx.restore();
}

/** Fine grain, which is what makes glass look sanded rather than just out of focus. */
function grain(ctx: CanvasRenderingContext2D, W: number, H: number) {
  const t = document.createElement("canvas");
  t.width = t.height = 128;
  const c = t.getContext("2d")!, d = c.createImageData(128, 128);
  for (let i = 0; i < d.data.length; i += 4) { const v = Math.random() * 255; d.data[i] = d.data[i + 1] = d.data[i + 2] = v; d.data[i + 3] = 11; }
  c.putImageData(d, 0, 0);
  ctx.fillStyle = ctx.createPattern(t, "repeat")!;
  ctx.fillRect(0, 0, W, H);
}

const toUrl = (c: HTMLCanvasElement, type: string) => new Promise<string>((ok, no) => c.toBlob((b) => (b ? ok(URL.createObjectURL(b)) : no(new Error("no picture"))), type, 0.9));

export function Scene({ accent, accent2, bg, blur, zoom }: { accent: Triplet; accent2: Triplet; bg: string; blur: number; zoom: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const made = useRef<string[]>([]);
  useEffect(() => {
    const root = document.documentElement;
    let live = true, timer = 0;
    const draw = async () => {
      const w = window.innerWidth, h = window.innerHeight;
      if (!w || !h) return;
      const a = rgb(accent), b = rgb(accent2), colours = [a, b, turn(mix(a, b, 0.5), 75)];
      // The sharp copy needs the screen's size; the blurred one doesn't.
      const big = document.createElement("canvas"), k = Math.min(1, 1600 / w);
      big.width = Math.round(w * k); big.height = Math.round(h * k);
      paint(big.getContext("2d")!, big.width, big.height, colours, bg);
      const small = document.createElement("canvas");
      small.width = Math.round(w / 2); small.height = Math.round(h / 2);
      const s = small.getContext("2d")!, r = Math.max(4, blur * 1.5) / 2;
      // A little larger than the window, so the blur doesn't darken the edges.
      drawBlurred(s, big, -2 * r, -2 * r, small.width + 4 * r, small.height + 4 * r, r, 1.25);
      // Measured on a tiny copy: bright scenes get a darker frost, so text is always readable.
      const tiny = document.createElement("canvas");
      tiny.width = 60; tiny.height = 40;
      const t = tiny.getContext("2d")!;
      t.drawImage(small, 0, 0, 60, 40);
      const veil = veilFor(t.getImageData(0, 0, 60, 40).data);
      grain(s, small.width, small.height);
      const urls = await Promise.all([toUrl(big, "image/jpeg"), toUrl(small, "image/png")]);
      if (!live) { urls.forEach((u) => URL.revokeObjectURL(u)); return; }
      const old = made.current;
      made.current = urls;
      if (ref.current) ref.current.style.backgroundImage = `url("${urls[0]}")`;
      root.style.setProperty("--frost", `url("${urls[1]}")`);
      root.style.setProperty("--frost-size", `${w / zoom}px ${h / zoom}px`);
      root.style.setProperty("--veil", String(veil));
      root.dataset.frost = "on";
      window.setTimeout(() => old.forEach((u) => URL.revokeObjectURL(u)), 1000);
    };
    const later = () => { window.clearTimeout(timer); timer = window.setTimeout(() => void draw().catch(() => {}), 140); };
    void draw().catch(() => {});
    window.addEventListener("resize", later);
    return () => { live = false; window.clearTimeout(timer); window.removeEventListener("resize", later); };
  }, [accent, accent2, bg, blur, zoom]);
  useEffect(() => () => {
    const root = document.documentElement;
    delete root.dataset.frost;
    for (const k of ["--frost", "--frost-size", "--veil"]) root.style.removeProperty(k);
    made.current.forEach((u) => URL.revokeObjectURL(u));
  }, []);
  return <div ref={ref} className="scene" aria-hidden />;
}
