// Bottom transport bar with progress, volume, speed and queue.
import { AudioLines, Heart, ListOrdered, Loader2, Maximize2, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, Volume1, Volume2, VolumeX } from "lucide-react";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { fmtSpeed, fmtTime } from "../lib/format";
import { livePosition, usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { Artwork, Badge, Slider, Toggle } from "./ui";
const SoundPresets = lazy(() => import("../pages/NowPlaying").then((m) => ({ default: m.SoundPresets })));

export function useLivePosition(fps = 30): number {
  const [p, setP] = useState(() => livePosition());
  const playing = usePlayer((s) => s.status.state === "playing");
  const statusAt = usePlayer((s) => s.statusAt);
  // Paused or stopped: follow status changes (seeks) only; no animation loop burning CPU.
  useEffect(() => {
    if (!playing) setP(livePosition());
  }, [playing, statusAt]);
  useEffect(() => {
    if (!playing) return;
    let raf = 0;
    let last = 0;
    const tick = (t: number) => {
      if (t - last > 1000 / fps) {
        last = t;
        setP(livePosition());
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [fps, playing]);
  return p;
}

export function ProgressBar() {
  const pos = useLivePosition(60);
  const dur = usePlayer((s) => s.status.duration ?? s.current?.duration ?? 0);
  const seek = usePlayer((s) => s.seek);
  const [drag, setDrag] = useState<number | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const frac = drag ?? (dur ? pos / dur : 0);
  const at = (x: number) => {
    const r = ref.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (x - r.left) / r.width));
  };
  return (
    <div className="flex w-full items-center gap-3 text-[11.5px] tabular-nums text-white/45">
      <span className="w-11 text-right">{fmtTime(drag != null ? drag * dur : pos)}</span>
      <div
        ref={ref}
        className="group relative h-4 flex-1 cursor-pointer"
        role="slider"
        aria-label="Seek"
        aria-valuemin={0}
        aria-valuemax={Math.round(dur)}
        aria-valuenow={Math.round(pos)}
        tabIndex={0}
        onPointerDown={(e) => {
          (e.target as HTMLElement).setPointerCapture(e.pointerId);
          setDrag(at(e.clientX));
        }}
        onPointerMove={(e) => drag != null && setDrag(at(e.clientX))}
        onPointerUp={(e) => {
          if (drag != null && dur) seek(at(e.clientX) * dur);
          setDrag(null);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowRight") seek(pos + 5);
          if (e.key === "ArrowLeft") seek(pos - 5);
        }}
      >
        <div className="absolute inset-x-0 top-1/2 h-1 -translate-y-1/2 rounded-full bg-white/[0.1] transition-all group-hover:h-1.5">
          <div className="h-full rounded-full bg-gradient-to-r from-accent to-accent2" style={{ width: `${frac * 100}%` }} />
        </div>
        <div
          className="absolute top-1/2 h-3 w-3 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white opacity-0 shadow transition-opacity group-hover:opacity-100"
          style={{ left: `${frac * 100}%` }}
        />
      </div>
      <span className="w-11">{fmtTime(dur)}</span>
    </div>
  );
}

export function PlayerBar() {
  const p = usePlayer();
  const go = useUi((s) => s.go);
  const playing = p.status.state === "playing";
  const t = p.current;
  const vol = p.params.muted ? 0 : p.params.volume;
  const VolIcon = vol === 0 ? VolumeX : vol < 0.5 ? Volume1 : Volume2;

  return (
    <footer className="glass-strong relative z-20 grid h-[92px] shrink-0 grid-cols-[minmax(240px,1fr)_minmax(420px,1.4fr)_minmax(240px,1fr)] items-center gap-6 border-t border-white/[0.06] px-5">
      <div className="flex min-w-0 items-center gap-3.5">
        {t ? (
          <>
            <button onClick={() => go({ name: "nowplaying" })} className="relative shrink-0" aria-label="Open Now Playing">
              <Artwork src={t.artwork} title={t.title} size={58} rounded="rounded-xl" className="shadow-lg" />
            </button>
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <button onClick={() => go({ name: "nowplaying" })} className="truncate text-left text-[14px] font-semibold hover:underline">{t.title}</button>
                {t.source === "soundcloud" && <Badge tone="sc">SoundCloud</Badge>}
                {t.source === "jamendo" && <Badge tone="accent" title={p.info?.attribution ?? undefined}>Jamendo</Badge>}
                {p.info?.preview && <Badge tone="warn">Preview</Badge>}
              </div>
              <div className="truncate text-[12.5px] text-white/50">{t.artist ?? t.scUser ?? "Unknown artist"}</div>
            </div>
            <button className={`icon-btn shrink-0 ${t.favourite ? "text-rose-400" : ""}`} aria-label="Favourite" onClick={() => p.toggleFavourite(t.id)}>
              <Heart className="h-4 w-4" fill={t.favourite ? "currentColor" : "none"} />
            </button>
          </>
        ) : (
          <span className="text-[13px] text-white/35">Pick something to play</span>
        )}
      </div>

      <div className="flex flex-col items-center gap-1.5">
        <div className="flex items-center gap-2">
          <button className={`icon-btn ${p.shuffle ? "text-accent2" : ""}`} aria-pressed={p.shuffle} aria-label="Shuffle" onClick={p.toggleShuffle}><Shuffle className="h-4 w-4" /></button>
          <button className="icon-btn" aria-label="Previous" onClick={p.previous}><SkipBack className="h-[18px] w-[18px]" fill="currentColor" /></button>
          <button
            className="mx-1 grid h-11 w-11 place-items-center rounded-full bg-white text-ink-900 shadow-[0_6px_24px_-6px_rgba(255,255,255,0.45)] transition hover:scale-105 active:scale-95"
            aria-label={playing ? "Pause" : "Play"}
            onClick={p.toggle}
          >
            {p.loading || p.status.buffering && playing ? <Loader2 className="h-5 w-5 animate-spin" /> : playing ? <Pause className="h-5 w-5" fill="currentColor" /> : <Play className="ml-0.5 h-5 w-5" fill="currentColor" />}
          </button>
          <button className="icon-btn" aria-label="Next" onClick={() => p.next()}><SkipForward className="h-[18px] w-[18px]" fill="currentColor" /></button>
          <button className={`icon-btn ${p.repeat !== "off" ? "text-accent2" : ""}`} aria-label={`Repeat ${p.repeat}`} onClick={p.cycleRepeat}>
            {p.repeat === "one" ? <Repeat1 className="h-4 w-4" /> : <Repeat className="h-4 w-4" />}
          </button>
        </div>
        <ProgressBar />
      </div>

      <div className="flex items-center justify-end gap-3">
        <button
          className={`chip gap-1.5 ${p.params.bypass ? "chip-on" : ""}`}
          aria-pressed={p.params.bypass}
          title={p.params.bypass ? "Hearing the original audio. Click to hear your preset again." : "Compare with the original audio (A/B)"}
          onClick={() => p.setParams({ bypass: !p.params.bypass })}
        >
          <AudioLines className="h-3.5 w-3.5" />{p.params.bypass ? "Original" : "A/B"}
        </button>
        <SpeedPill />
        <button className={`icon-btn ${useUi.getState().queueOpen ? "text-accent2" : ""}`} aria-label="Queue" onClick={() => useUi.setState((s) => ({ queueOpen: !s.queueOpen }))}>
          <ListOrdered className="h-4 w-4" />
        </button>
        <div className="flex w-[150px] items-center gap-2">
          <button className="icon-btn h-8 w-8" aria-label={p.params.muted ? "Unmute" : "Mute"} onClick={() => p.setParams({ muted: !p.params.muted })}>
            <VolIcon className="h-4 w-4" />
          </button>
          <Slider label="Volume" min={0} max={1} step={0.01} value={vol} onChange={(v) => p.setParams({ volume: v, muted: false })} />
        </div>
        <button className="icon-btn" aria-label="Now Playing" onClick={() => go({ name: "nowplaying" })}><Maximize2 className="h-4 w-4" /></button>
      </div>
    </footer>
  );
}

/** Speed pill in the player bar. Click opens a quick panel: speed slider, Preserve Pitch, 1x reset. */
function SpeedPill() {
  const speed = usePlayer((s) => s.params.speed);
  const preserve = usePlayer((s) => s.params.preservePitch);
  const locked = usePlayer((s) => !!s.info?.locked);
  const lockReason = usePlayer((s) => s.info?.lockReason);
  const setParams = usePlayer((s) => s.setParams);
  const step = usePlayer((s) => s.speedStep);
  const go = useUi((s) => s.go);
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc); };
  }, [open]);

  return (
    <div ref={ref} className="relative">
      <button
        onClick={() => setOpen((o) => !o)}
        onWheel={(e) => !locked && step(e.deltaY < 0)}
        aria-expanded={open}
        title={locked ? "Speed locked for this SoundCloud track" : "Playback speed: click for options, scroll to adjust"}
        className={`flex h-8 items-center gap-1.5 rounded-full border px-3 font-display text-[12.5px] font-semibold tabular-nums transition ${
          locked ? "border-white/10 text-white/35" : speed !== 1 ? "border-accent/40 bg-accent/15 text-white shadow-glow" : "border-white/10 text-white/70 hover:text-white"
        }`}
      >
        {locked ? "1.00x" : fmtSpeed(speed)}
        {!locked && !preserve && <span className="h-1.5 w-1.5 rounded-full bg-amber-300" title="Pitch follows speed" />}
      </button>
      {open && (
        <div className="glass-strong absolute bottom-12 right-0 z-50 w-[340px] rounded-2xl p-4 shadow-glass" role="dialog" aria-label="Playback speed">
          <div className="mb-3 flex items-center justify-between">
            <span className="font-display text-[14px] font-semibold">Playback Speed</span>
            <button className="rounded-md bg-white/[0.08] px-2 py-1 text-[10.5px] font-semibold uppercase tracking-wide text-white/70 hover:text-white"
              onClick={() => { setOpen(false); go({ name: "nowplaying" }); }}>Settings</button>
          </div>
          {locked ? (
            <p className="text-[12px] leading-relaxed text-white/55">{lockReason}</p>
          ) : (
            <>
              <div className="flex items-center gap-3">
                <span className="text-[12px] tabular-nums text-white/50">0.5x</span>
                <Slider label="Playback speed" min={0.5} max={2} step={0.05} value={speed} onChange={(v) => setParams({ speed: v })} />
                <span className="text-[12px] tabular-nums text-white/50">2x</span>
              </div>
              <div className="mt-1 text-center font-display text-[20px] font-semibold tabular-nums grad-text">{fmtSpeed(speed)}</div>
              <div className="mt-3 flex items-center justify-between border-t border-white/[0.07] pt-3">
                <label className="flex cursor-pointer items-center gap-2.5 text-[13px] text-white/80">
                  <Toggle label="Preserve Pitch" on={preserve} onChange={(v) => setParams({ preservePitch: v })} />
                  Preserve Pitch
                </label>
                <button className="rounded-md bg-white/[0.08] px-2 py-1 text-[11px] font-semibold text-white/70 hover:text-white disabled:opacity-40"
                  disabled={speed === 1} onClick={() => setParams({ speed: 1 })} title="Reset to 1x">1x</button>
              </div>
              <p className="mt-2 text-[11px] text-white/40">{preserve ? "Key stays the same at any speed." : "Off: pitch rises and falls with speed, like a record."}</p>
              <div className="mt-3 border-t border-white/[0.07] pt-3">
                <div className="label mb-2">Presets</div>
                <Suspense fallback={null}><SoundPresets compact /></Suspense>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
