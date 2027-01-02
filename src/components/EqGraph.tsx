// Live EQ frequency-response graph. The curve comes from the Rust engine (`eq_response`), computed
// from the exact filter designs the audio runs through; a live spectrum is drawn behind it.
// In parametric mode each band has a handle: drag to move frequency/gain, scroll to change Q.
import { useEffect, useRef, useState } from "react";
import { api, type AudioParams, type PeqBand } from "../lib/api";
import { useLiveSpectrum } from "./Visual";

const MIN_F = 20;
const MAX_F = 20000;
const RANGE_DB = 18;
const SPEC_LO = 30;
const SPEC_HI = 16000;

const fToX = (f: number) => Math.log(f / MIN_F) / Math.log(MAX_F / MIN_F);
const xToF = (x: number) => MIN_F * Math.pow(MAX_F / MIN_F, Math.min(1, Math.max(0, x)));
const dbToY = (db: number) => 0.5 - db / (2 * RANGE_DB);
const yToDb = (y: number) => (0.5 - y) * 2 * RANGE_DB;
export const fmtHz = (f: number) => (f >= 1000 ? `${(f / 1000).toFixed(f >= 10000 ? 0 : 1)}k` : `${Math.round(f)}`);
const usesGain = (b: PeqBand) => b.kind === "peak" || b.kind === "lowShelf" || b.kind === "highShelf";
const BAND_COLORS = ["#a78bfa", "#818cf8", "#60a5fa", "#38bdf8", "#22d3ee", "#2dd4bf", "#34d399", "#f472b6"];

export function EqGraph({
  params, onBand, selected, onSelect, height = 260,
}: {
  params: AudioParams; onBand?: (i: number, b: Partial<PeqBand>) => void; selected?: number | null; onSelect?: (i: number) => void; height?: number;
}) {
  const [curve, setCurve] = useState<{ freqs: number[]; db: number[] } | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const spectrum = useLiveSpectrum();
  const drag = useRef<number | null>(null);

  // Refetch the curve whenever anything tone-related changes (coalesced to one call per frame).
  const key = JSON.stringify([params.eq, params.peq, params.eqParametric, params.eqEnabled, params.bassDb, params.trebleDb,
    params.lowpassHz, params.highpassHz, params.gainDb, params.autoHeadroom, params.bypass]);
  useEffect(() => {
    let alive = true;
    const id = requestAnimationFrame(() => api.eqResponse(240).then((c) => alive && setCurve(c)).catch(() => {}));
    return () => { alive = false; cancelAnimationFrame(id); };
  }, [key]);

  // Live spectrum behind the curve.
  useEffect(() => {
    let raf = 0;
    const smooth = new Float32Array(64);
    const draw = () => {
      raf = requestAnimationFrame(draw);
      const c = canvasRef.current;
      if (!c) return;
      const w = c.clientWidth, h = c.clientHeight, dpr = window.devicePixelRatio || 1;
      if (c.width !== Math.round(w * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr); }
      const g = c.getContext("2d");
      if (!g) return;
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, w, h);
      const f = spectrum.frame;
      const fresh = f && performance.now() - spectrum.at < 500;
      const n = smooth.length;
      for (let i = 0; i < n; i++) smooth[i] = smooth[i] * 0.75 + (fresh ? f!.bands[i] ?? 0 : 0) * 0.25;
      const grad = g.createLinearGradient(0, h, 0, 0);
      grad.addColorStop(0, "rgba(56,189,248,0.02)");
      grad.addColorStop(1, "rgba(139,92,246,0.22)");
      g.fillStyle = grad;
      g.beginPath();
      g.moveTo(fToX(SPEC_LO) * w, h);
      for (let i = 0; i < n; i++) {
        const fc = SPEC_LO * Math.pow(SPEC_HI / SPEC_LO, (i + 0.5) / n);
        g.lineTo(fToX(fc) * w, h - smooth[i] * h * 0.9);
      }
      g.lineTo(fToX(SPEC_HI) * w, h);
      g.closePath();
      g.fill();
    };
    draw();
    return () => cancelAnimationFrame(raf);
  }, [spectrum]);

  const path = curve
    ? curve.freqs.map((f, i) => `${i ? "L" : "M"}${(fToX(f) * 1000).toFixed(1)},${(Math.min(1, Math.max(0, dbToY(curve.db[i]))) * 1000).toFixed(1)}`).join(" ")
    : "";
  const parametric = params.eqParametric && params.eqEnabled;

  const toBand = (e: React.PointerEvent | PointerEvent, i: number) => {
    const r = boxRef.current!.getBoundingClientRect();
    const x = (e.clientX - r.left) / r.width;
    const y = (e.clientY - r.top) / r.height;
    const b = params.peq[i];
    const freq = Math.round(xToF(x));
    onBand?.(i, usesGain(b) ? { freq, gainDb: Math.round(Math.max(-RANGE_DB, Math.min(RANGE_DB, yToDb(y))) * 2) / 2 } : { freq });
  };

  return (
    <div ref={boxRef} className="relative w-full select-none overflow-hidden rounded-2xl border border-white/[0.06] bg-[#070b18]/60" style={{ height }}>
      <canvas ref={canvasRef} className="absolute inset-0 h-full w-full" aria-hidden />
      <svg viewBox="0 0 1000 1000" preserveAspectRatio="none" className="absolute inset-0 h-full w-full" aria-label="Equaliser frequency response">
        {[50, 100, 200, 500, 1000, 2000, 5000, 10000].map((f) => (
          <line key={f} x1={fToX(f) * 1000} x2={fToX(f) * 1000} y1={0} y2={1000} stroke="white" strokeOpacity={f === 100 || f === 1000 || f === 10000 ? 0.08 : 0.04} vectorEffect="non-scaling-stroke" />
        ))}
        {[-12, -6, 0, 6, 12].map((d) => (
          <line key={d} x1={0} x2={1000} y1={dbToY(d) * 1000} y2={dbToY(d) * 1000} stroke="white" strokeOpacity={d === 0 ? 0.14 : 0.05} vectorEffect="non-scaling-stroke" />
        ))}
        <defs>
          <linearGradient id="eqline" x1="0" x2="1" y1="0" y2="0">
            <stop offset="0" stopColor="rgb(var(--accent))" />
            <stop offset="1" stopColor="rgb(var(--accent2))" />
          </linearGradient>
          <linearGradient id="eqfill" x1="0" x2="0" y1="0" y2="1">
            <stop offset="0" stopColor="rgb(var(--accent))" stopOpacity="0.28" />
            <stop offset="0.5" stopColor="rgb(var(--accent))" stopOpacity="0.04" />
            <stop offset="1" stopColor="rgb(var(--accent2))" stopOpacity="0.28" />
          </linearGradient>
        </defs>
        {curve && <path d={`${path} L1000,500 L0,500 Z`} fill="url(#eqfill)" />}
        {curve && <path d={path} fill="none" stroke="url(#eqline)" strokeWidth={2.5} vectorEffect="non-scaling-stroke" style={{ filter: "drop-shadow(0 0 6px rgba(139,92,246,0.6))" }} />}
      </svg>
      {["50", "100", "200", "500", "1k", "2k", "5k", "10k"].map((l, i) => (
        <span key={l} className="pointer-events-none absolute bottom-1 -translate-x-1/2 text-[11.5px] text-white/60" style={{ left: `${fToX([50, 100, 200, 500, 1000, 2000, 5000, 10000][i]) * 100}%` }}>{l}</span>
      ))}
      {[12, 6, 0, -6, -12].map((d) => (
        <span key={d} className="pointer-events-none absolute left-1.5 -translate-y-1/2 text-[11.5px] tabular-nums text-white/60" style={{ top: `${dbToY(d) * 100}%` }}>{d > 0 ? `+${d}` : d}</span>
      ))}
      {parametric && params.peq.map((b, i) => (
        <button
          key={i}
          aria-label={`Band ${i + 1}: ${fmtHz(b.freq)} Hz`}
          className={`absolute grid h-6 w-6 -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full border text-[11.5px] font-bold text-white shadow-lg transition-[box-shadow,opacity] ${selected === i ? "ring-2 ring-white/70" : ""} ${b.enabled ? "" : "opacity-35"}`}
          style={{
            left: `${fToX(b.freq) * 100}%`,
            top: `${(usesGain(b) ? dbToY(b.gainDb) : 0.5) * 100}%`,
            background: `${BAND_COLORS[i]}cc`, borderColor: BAND_COLORS[i], boxShadow: `0 0 14px ${BAND_COLORS[i]}88`,
            cursor: "grab",
          }}
          onPointerDown={(e) => { (e.target as HTMLElement).setPointerCapture(e.pointerId); drag.current = i; onSelect?.(i); }}
          onPointerMove={(e) => { if (drag.current === i) toBand(e, i); }}
          onPointerUp={() => (drag.current = null)}
          onWheel={(e) => onBand?.(i, { q: Math.round(Math.max(0.1, Math.min(10, b.q * (e.deltaY < 0 ? 1.12 : 1 / 1.12))) * 100) / 100 })}
          onDoubleClick={() => onBand?.(i, { gainDb: 0 })}
        >
          {i + 1}
        </button>
      ))}
    </div>
  );
}

export { BAND_COLORS, usesGain };
