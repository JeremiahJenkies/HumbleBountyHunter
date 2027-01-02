// Real-time visualiser and the interactive track waveform. Both draw on canvas with rAF and
// interpolate between engine frames so motion stays smooth at any refresh rate.
import { useEffect, useRef, useState } from "react";
import { api, on, type VizFrame } from "../lib/api";
import { livePosition, usePlayer } from "../store/player";
import { useUi } from "../store/ui";

const latest: { frame: VizFrame | null; at: number } = { frame: null, at: 0 };
let vizListeners = 0;
let unlisten: (() => void) | null = null;

function useVizFeed() {
  useEffect(() => {
    vizListeners++;
    if (!unlisten) on<VizFrame>("viz", (f) => { latest.frame = f; latest.at = performance.now(); }).then((u) => (unlisten = u));
    api.visualiser(true).catch(() => {});
    return () => {
      vizListeners--;
      if (vizListeners === 0) api.visualiser(false).catch(() => {});
    };
  }, []);
}

/** Subscribe to the engine's analysis frames; returns the shared, continuously updated holder. */
export function useLiveSpectrum(): { frame: VizFrame | null; at: number } {
  useVizFeed();
  return latest;
}

function cssColor(name: string): [number, number, number] {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim().split(/\s+/).map(Number);
  return v.length === 3 ? (v as [number, number, number]) : [139, 92, 246];
}

export type VizMode = "bars" | "wave" | "radial" | "spectrum";

export function Visualiser({ mode, className = "", height = 180 }: { mode: VizMode; className?: string; height?: number }) {
  useVizFeed();
  const ref = useRef<HTMLCanvasElement>(null);
  const playing = usePlayer((s) => s.status.state === "playing");
  const animations = useUi((s) => s.settings.animations);

  useEffect(() => {
    const c = ref.current!;
    const ctx = c.getContext("2d")!;
    let raf = 0;
    const bands = new Float32Array(64);
    const wave = new Float32Array(128);
    let bass = 0, mid = 0, treble = 0, beat = 0;
    const a1 = cssColor("--accent"), a2 = cssColor("--accent2");
    const resize = () => {
      const r = c.getBoundingClientRect();
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      c.width = Math.max(1, r.width * dpr);
      c.height = Math.max(1, r.height * dpr);
    };
    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(c);

    let idle = 0;
    const draw = () => {
      const f = latest.frame;
      const fresh = f && performance.now() - latest.at < 400 && playing;
      // Paused: let the bars settle for a moment, then stop drawing until playback resumes.
      idle = fresh ? 0 : idle + 1;
      if (idle > 90) return;
      const k = 0.28;
      for (let i = 0; i < 64; i++) bands[i] += ((fresh ? f!.bands[i] : 0) - bands[i]) * k;
      for (let i = 0; i < 128; i++) wave[i] += ((fresh ? f!.wave[i] : 0) - wave[i]) * 0.4;
      bass += ((fresh ? f!.bass : 0) - bass) * 0.2;
      mid += ((fresh ? f!.mid : 0) - mid) * 0.2;
      treble += ((fresh ? f!.treble : 0) - treble) * 0.2;
      beat = fresh && f!.beat ? 1 : beat * 0.9;

      const W = c.width, H = c.height;
      ctx.clearRect(0, 0, W, H);
      const grad = ctx.createLinearGradient(0, H, W, 0);
      grad.addColorStop(0, `rgb(${a1.join(",")})`);
      grad.addColorStop(1, `rgb(${a2.join(",")})`);

      if (mode === "bars" || mode === "spectrum") {
        const n = mode === "bars" ? 48 : 64;
        const gap = mode === "bars" ? W / n * 0.35 : 1;
        const bw = W / n - gap;
        for (let i = 0; i < n; i++) {
          const v = bands[Math.floor((i * 64) / n)];
          const h = Math.max(2, v * H * 0.92);
          ctx.fillStyle = grad;
          ctx.globalAlpha = 0.35 + v * 0.65;
          const x = i * (bw + gap) + gap / 2;
          if (mode === "bars") {
            const r = Math.min(bw / 2, 6);
            roundRect(ctx, x, H - h, bw, h, r);
            ctx.fill();
            ctx.globalAlpha = 0.12 * v;
            roundRect(ctx, x, H - h - 4, bw, 3, 2);
            ctx.fill();
          } else {
            ctx.fillRect(x, H / 2 - h / 2, bw, h);
          }
        }
        ctx.globalAlpha = 1;
      } else if (mode === "wave") {
        ctx.lineWidth = 2.5 * (window.devicePixelRatio || 1);
        ctx.strokeStyle = grad;
        ctx.shadowColor = `rgba(${a2.join(",")},0.6)`;
        ctx.shadowBlur = 18;
        ctx.beginPath();
        for (let i = 0; i < 128; i++) {
          const x = (i / 127) * W;
          const y = H / 2 + wave[i] * H * 0.42;
          i ? ctx.lineTo(x, y) : ctx.moveTo(x, y);
        }
        ctx.stroke();
        ctx.shadowBlur = 0;
      } else {
        const cx = W / 2, cy = H / 2;
        const R = Math.min(W, H) * (0.22 + bass * 0.05 + beat * 0.03);
        ctx.strokeStyle = grad;
        ctx.lineCap = "round";
        ctx.lineWidth = Math.max(2, (Math.PI * 2 * R) / 64 * 0.45);
        for (let i = 0; i < 64; i++) {
          const a = (i / 64) * Math.PI * 2 - Math.PI / 2;
          const l = R + 4 + bands[i] * Math.min(W, H) * 0.24;
          ctx.globalAlpha = 0.4 + bands[i] * 0.6;
          ctx.beginPath();
          ctx.moveTo(cx + Math.cos(a) * R, cy + Math.sin(a) * R);
          ctx.lineTo(cx + Math.cos(a) * l, cy + Math.sin(a) * l);
          ctx.stroke();
        }
        ctx.globalAlpha = 0.18 + beat * 0.3;
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(cx, cy, R * 0.82, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      raf = requestAnimationFrame(draw);
    };
    if (animations || mode) raf = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [mode, playing, animations]);

  return <canvas ref={ref} className={`w-full ${className}`} style={{ height }} aria-label={`Audio visualiser (${mode})`} role="img" />;
}

/** Bass / mid / treble activity meters. */
export function BandMeters() {
  useVizFeed();
  const [v, setV] = useState({ bass: 0, mid: 0, treble: 0, beat: false });
  useEffect(() => {
    let raf = 0;
    const s = { bass: 0, mid: 0, treble: 0 };
    let beatUntil = 0;
    const tick = () => {
      const f = latest.frame;
      const fresh = f && performance.now() - latest.at < 400 && usePlayer.getState().status.state === "playing";
      s.bass += ((fresh ? f!.bass : 0) - s.bass) * 0.2;
      s.mid += ((fresh ? f!.mid : 0) - s.mid) * 0.2;
      s.treble += ((fresh ? f!.treble : 0) - s.treble) * 0.2;
      if (fresh && f!.beat) beatUntil = performance.now() + 120;
      const settled = !fresh && s.bass < 0.002 && s.mid < 0.002 && s.treble < 0.002;
      if (settled) {
        // Nothing moving: check again occasionally instead of re-rendering every frame.
        setV((prev) => (prev.bass || prev.mid || prev.treble || prev.beat ? { bass: 0, mid: 0, treble: 0, beat: false } : prev));
        raf = window.setTimeout(() => requestAnimationFrame(tick), 250) as unknown as number;
        return;
      }
      setV({ ...s, beat: performance.now() < beatUntil });
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => { cancelAnimationFrame(raf); window.clearTimeout(raf); };
  }, []);
  return (
    <div className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-2.5">
      {(["bass", "mid", "treble"] as const).map((k) => (
        <div key={k} className="contents">
          <span className="w-12 text-[11.5px] capitalize text-white/65">{k}</span>
          <div className="h-1.5 overflow-hidden rounded-full bg-white/[0.07]">
            <div className="h-full rounded-full bg-gradient-to-r from-accent to-accent2" style={{ width: `${Math.round(v[k] * 100)}%` }} />
          </div>
        </div>
      ))}
      <span className="text-[11.5px] text-white/65">Beat</span>
      <span className={`h-2.5 w-2.5 rounded-full transition ${v.beat ? "bg-accent2 shadow-[0_0_12px_rgb(var(--accent2))]" : "bg-white/10"}`} />
    </div>
  );
}

/** Track overview waveform that doubles as the seek bar. */
export function WaveSeek({ trackId, height = 72 }: { trackId: number | null; height?: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [peaks, setPeaks] = useState<number[] | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const seek = usePlayer((s) => s.seek);

  useEffect(() => {
    setPeaks(null);
    if (trackId == null) return;
    let cancelled = false;
    let tries = 0;
    const load = () =>
      api.waveform(trackId, 480).then((p) => !cancelled && setPeaks(p)).catch(() => {
        // SoundCloud files may still be downloading.
        if (!cancelled && tries++ < 5) setTimeout(load, 1500);
      });
    load();
    return () => {
      cancelled = true;
    };
  }, [trackId]);

  useEffect(() => {
    const c = ref.current!;
    const ctx = c.getContext("2d")!;
    let raf = 0, last = "";
    const a1 = cssColor("--accent"), a2 = cssColor("--accent2");
    const draw = () => {
      const r = c.getBoundingClientRect();
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      if (c.width !== Math.round(r.width * dpr)) c.width = Math.round(r.width * dpr);
      if (c.height !== Math.round(r.height * dpr)) c.height = Math.round(r.height * dpr);
      const W = c.width, H = c.height;
      const st = usePlayer.getState();
      const dur = st.status.duration ?? st.current?.duration ?? 0;
      const prog = dur > 0 ? livePosition(st) / dur : 0;
      const p = peaks ?? new Array(160).fill(0.08);
      const n = Math.min(p.length, Math.floor(W / (3 * dpr)));
      const bw = W / n;
      // Only draw when another bar fills up (or the size changes), not on every frame.
      const key = `${W}x${H}:${Math.ceil(prog * n)}`;
      if (key === last) { raf = requestAnimationFrame(draw); return; }
      last = key;
      ctx.clearRect(0, 0, W, H);
      const grad = ctx.createLinearGradient(0, 0, W, 0);
      grad.addColorStop(0, `rgb(${a1.join(",")})`);
      grad.addColorStop(0.5, "rgb(255,120,210)");
      grad.addColorStop(1, `rgb(${a2.join(",")})`);
      for (let i = 0; i < n; i++) {
        const v = p[Math.floor((i * p.length) / n)];
        const h = Math.max(2 * dpr, v * H * 0.9);
        const x = i * bw;
        const played = i / n < prog;
        ctx.fillStyle = played ? grad : hover != null && i / n < hover ? "rgba(255,255,255,0.45)" : "rgba(255,255,255,0.26)";
        roundRect(ctx, x + bw * 0.18, (H - h) / 2, bw * 0.64, h, Math.min(bw * 0.32, 3 * dpr));
        ctx.fill();
      }
      raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
  }, [peaks, hover]);

  const frac = (e: React.PointerEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  };

  return (
    <canvas
      ref={ref}
      className="w-full cursor-pointer"
      style={{ height }}
      role="slider"
      aria-label="Seek"
      aria-valuemin={0}
      aria-valuemax={100}
      tabIndex={0}
      onPointerMove={(e) => setHover(frac(e))}
      onPointerLeave={() => setHover(null)}
      onPointerDown={(e) => {
        const st = usePlayer.getState();
        const dur = st.status.duration ?? st.current?.duration ?? 0;
        if (dur) seek(frac(e) * dur);
      }}
    />
  );
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}
