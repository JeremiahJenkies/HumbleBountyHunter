// Bottom transport bar with progress, volume, speed and queue.
import { Heart, ListOrdered, Loader2, Maximize2, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, Volume1, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { fmtSpeed, fmtTime } from "../lib/format";
import { livePosition, usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { Artwork, Badge, Slider } from "./ui";

export function useLivePosition(fps = 30): number {
  const [p, setP] = useState(0);
  useEffect(() => {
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
  }, [fps]);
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

/** Speed shown everywhere; click to open the Now Playing speed panel, wheel to adjust. */
function SpeedPill() {
  const speed = usePlayer((s) => s.params.speed);
  const locked = usePlayer((s) => !!s.info?.locked);
  const step = usePlayer((s) => s.speedStep);
  const go = useUi((s) => s.go);
  return (
    <button
      onClick={() => go({ name: "nowplaying" })}
      onWheel={(e) => !locked && step(e.deltaY < 0)}
      title={locked ? "Speed locked for this SoundCloud track" : "Playback speed — scroll to adjust, [ and ] keys"}
      className={`h-8 rounded-full border px-3 font-display text-[12.5px] font-semibold tabular-nums transition ${
        locked ? "border-white/10 text-white/35" : speed !== 1 ? "border-accent/40 bg-accent/15 text-white shadow-glow" : "border-white/10 text-white/70 hover:text-white"
      }`}
    >
      {locked ? "1.00x" : fmtSpeed(speed)}
    </button>
  );
}
