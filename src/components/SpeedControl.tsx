// The signature control: large readout, smooth slider, presets, custom input, pitch controls.
import { Gauge, Lock, RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";
import { clampSpeed, fmtSpeed, QUICK_PRESETS } from "../lib/format";
import { usePlayer } from "../store/player";
import { Slider, Toggle } from "./ui";

export function SpeedControl({ variant = "full" }: { variant?: "full" | "compact" }) {
  const params = usePlayer((s) => s.params);
  const setParams = usePlayer((s) => s.setParams);
  const info = usePlayer((s) => s.info);
  const locked = !!info?.locked;
  const [draft, setDraft] = useState(params.speed.toFixed(2));
  useEffect(() => setDraft(params.speed.toFixed(2)), [params.speed]);

  const commitDraft = () => {
    const v = clampSpeed(parseFloat(draft.replace(",", ".").replace("x", "")));
    setParams({ speed: v });
    setDraft(v.toFixed(2));
  };
  const pct = Math.round((params.speed - 1) * 100);

  if (variant === "compact") {
    return (
      <div className="flex items-center gap-2" title={locked ? info?.lockReason ?? "" : "Playback speed"}>
        <Gauge className="h-4 w-4 text-white/65" />
        <span className={`w-12 text-right font-display text-[13px] font-semibold tabular-nums ${params.speed !== 1 ? "grad-text" : "text-white/80"}`}>{locked ? "1.00x" : fmtSpeed(params.speed)}</span>
      </div>
    );
  }

  return (
    <div className="glass rounded-3xl p-5">
      <div className="flex items-start justify-between gap-4">
        <div>
          <div className="label mb-1 flex items-center gap-1.5"><Gauge className="h-3.5 w-3.5" /> Playback speed</div>
          <div className="flex items-baseline gap-3">
            <span className={`font-display text-[52px] font-semibold leading-none tracking-tight tabular-nums ${locked ? "text-white/65" : "grad-text"}`}>
              {(locked ? 1 : params.speed).toFixed(2)}<span className="text-[28px]">x</span>
            </span>
            {!locked && pct !== 0 && <span className={`text-[13px] font-medium ${pct > 0 ? "text-accent2" : "text-accent"}`}>{pct > 0 ? "+" : ""}{pct}%</span>}
          </div>
        </div>
        <div className="flex items-center gap-2">
          <label className="relative">
            <span className="sr-only">Custom speed</span>
            <input
              className="input h-9 w-[84px] text-center font-semibold tabular-nums"
              value={draft}
              disabled={locked}
              inputMode="decimal"
              onChange={(e) => setDraft(e.target.value)}
              onBlur={commitDraft}
              onKeyDown={(e) => {
                if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                if (e.key === "ArrowUp") { e.preventDefault(); setParams({ speed: clampSpeed(params.speed + 0.01) }); }
                if (e.key === "ArrowDown") { e.preventDefault(); setParams({ speed: clampSpeed(params.speed - 0.01) }); }
              }}
            />
          </label>
          <button className="btn h-9 px-3" disabled={locked || params.speed === 1} onClick={() => setParams({ speed: 1 })} title="Reset to 1.00x (0)">
            <RotateCcw className="h-4 w-4" /> Reset
          </button>
        </div>
      </div>

      {locked ? (
        <p className="mt-4 flex items-start gap-2 rounded-2xl bg-white/[0.04] p-3 text-[12.5px] leading-relaxed text-white/[0.72]">
          <Lock className="mt-0.5 h-4 w-4 shrink-0 text-amber-300" />
          {info?.lockReason}
        </p>
      ) : (
        <>
          <div className="relative mt-5">
            <Slider label="Playback speed" min={0.5} max={2} step={0.01} value={params.speed} onChange={(v) => setParams({ speed: v })} />
            <div className="mt-1 flex justify-between text-[11.5px] text-white/60 tabular-nums">
              <span>0.50x</span><span className="-ml-6">1.00x</span><span>1.50x</span><span>2.00x</span>
            </div>
          </div>
          <div className="mt-4 flex flex-wrap gap-1.5">
            {QUICK_PRESETS.map((p) => (
              <button key={p} className={`chip ${Math.abs(params.speed - p) < 0.001 ? "chip-on" : ""}`} onClick={() => setParams({ speed: p })}>
                {p.toFixed(2)}x
              </button>
            ))}
          </div>
          <div className="mt-5 grid grid-cols-[1fr_auto] items-center gap-x-4 gap-y-3 border-t border-white/[0.06] pt-4">
            <div>
              <div className="text-[13px] font-medium">Preserve pitch</div>
              <div className="text-[11.5px] text-white/65">{params.preservePitch ? "Time-stretching keeps the original key" : "Vinyl style: pitch follows speed"}</div>
            </div>
            <Toggle label="Preserve pitch" on={params.preservePitch} onChange={(v) => setParams({ preservePitch: v })} />
            <div>
              <div className="flex items-center gap-2 text-[13px] font-medium">
                Pitch <span className="tabular-nums text-white/70">{params.semitones > 0 ? "+" : ""}{params.semitones.toFixed(1)} st</span>
              </div>
              <Slider label="Pitch in semitones" min={-12} max={12} step={0.5} value={params.semitones} onChange={(v) => setParams({ semitones: v })} className="mt-1" />
            </div>
            <button className="btn h-8 px-2.5 text-[12px]" disabled={params.semitones === 0} onClick={() => setParams({ semitones: 0 })}>0 st</button>
          </div>
        </>
      )}
    </div>
  );
}
