// Bottom transport bar with progress, volume, speed and queue.
import { AudioLines, ChevronUp, Heart, ListOrdered, Loader2, Lock, Maximize2, Music, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, Volume1, Volume2, VolumeX } from "lucide-react";
import { useShallow } from "zustand/react/shallow";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { fmtSpeed, fmtTime } from "../lib/format";
import { forgetSound, hasOwnSound, onSongSound } from "../lib/songSound";
import { fromPos, snap, SNAPS, toPos } from "../lib/speed";
import { heardSpeed, livePosition, usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { LoopClip } from "./LoopClip";
import { BlendButton } from "./BlendPanel";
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

/** Runs `draw` with the playhead every frame while music plays, and once after every seek. It
 *  moves things directly, so a playing song doesn't re-render any component. */
export function usePlayhead(draw: (pos: number) => void, fps = 60) {
  const f = useRef(draw);
  f.current = draw;
  useEffect(() => {
    let raf = 0, last = 0;
    const tick = (t: number) => {
      if (t - last > 1000 / fps - 2) { last = t; f.current(livePosition()); }
      raf = requestAnimationFrame(tick);
    };
    const arrange = () => {
      const on = usePlayer.getState().status.state === "playing" && !document.hidden;
      if (on && !raf) raf = requestAnimationFrame(tick);
      if (!on) { cancelAnimationFrame(raf); raf = 0; f.current(livePosition()); }
    };
    arrange();
    const un = usePlayer.subscribe((s, was) => { if (s.statusAt !== was.statusAt || s.status.state !== was.status.state || s.current !== was.current) arrange(); });
    document.addEventListener("visibilitychange", arrange);
    return () => { un(); cancelAnimationFrame(raf); raf = 0; document.removeEventListener("visibilitychange", arrange); };
  }, [fps]);
}

export function ProgressBar() {
  const dur = usePlayer((s) => s.status.duration ?? s.current?.duration ?? 0);
  const seek = usePlayer((s) => s.seek);
  const loop = usePlayer((s) => s.loop);
  // Times are what you hear: a 1:50 song lasts 2:10 at 0.85x.
  const speed = usePlayer(heardSpeed);
  const drag = useRef<number | null>(null);
  const ref = useRef<HTMLDivElement>(null), fill = useRef<HTMLDivElement>(null), head = useRef<HTMLDivElement>(null), time = useRef<HTMLSpanElement>(null);
  const shown = useRef({ x: -1, dur: 0, speed: 1 }), width = useRef(1000);
  useEffect(() => { const ro = new ResizeObserver(([e]) => { width.current = e.contentRect.width; }); ro.observe(ref.current!); return () => ro.disconnect(); }, []);
  const draw = (pos: number) => {
    const x = drag.current ?? (dur ? Math.min(1, pos / dur) : 0);
    // Less than half a pixel can't be seen: leave the screen alone.
    if (Math.abs(x - shown.current.x) * width.current < 0.5 && shown.current.dur === dur && shown.current.speed === speed && x !== 0) return;
    shown.current = { x, dur, speed };
    if (fill.current) fill.current.style.transform = `scaleX(${x})`;
    if (head.current) head.current.style.transform = `translateX(${x * 100}%)`;
    const t = fmtTime((x * dur) / speed);
    if (time.current && time.current.textContent !== t) {
      time.current.textContent = t;
      ref.current?.setAttribute("aria-valuenow", String(Math.round((x * dur) / speed)));
    }
  };
  usePlayhead(draw, 30);
  useEffect(() => draw(livePosition()));
  const at = (x: number) => {
    const r = ref.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (x - r.left) / r.width));
  };
  return (
    <div className="flex w-full items-center gap-3 text-[11.5px] tabular-nums text-white/75">
      <span ref={time} className="w-11 text-right" />
      <div
        ref={ref}
        className="group relative h-4 flex-1 cursor-pointer"
        role="slider"
        aria-label="Seek"
        aria-valuemin={0}
        aria-valuemax={Math.round(dur / speed)}
        tabIndex={0}
        onPointerDown={(e) => {
          (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
          drag.current = at(e.clientX);
          draw(0);
        }}
        onPointerMove={(e) => { if (drag.current != null) { drag.current = at(e.clientX); draw(0); } }}
        onPointerUp={(e) => {
          if (drag.current != null && dur) seek(at(e.clientX) * dur);
          drag.current = null;
        }}
        onPointerCancel={() => { drag.current = null; }}
        onKeyDown={(e) => {
          if (e.key === "ArrowRight") seek(livePosition() + 5);
          if (e.key === "ArrowLeft") seek(livePosition() - 5);
        }}
      >
        <div className="absolute inset-x-0 top-1/2 h-1.5 -translate-y-1/2 overflow-hidden rounded-full bg-white/[0.14] shadow-[inset_0_1px_2px_rgb(0_0_0/0.5)]"><div ref={fill} className="prog-fill" /></div>
        {loop.a != null && dur > 0 && (
          <div className="pointer-events-none absolute top-1/2 h-3.5 -translate-y-1/2 rounded-[3px] border-x-2 border-white/90 bg-white/20" aria-hidden
            style={{ left: `${(loop.a / dur) * 100}%`, width: loop.b != null ? `${((loop.b - loop.a) / dur) * 100}%` : 0 }} />
        )}
        <div ref={head} className="prog-head" />
      </div>
      <span className="w-11" title={speed !== 1 ? `${fmtTime(dur)} at normal speed` : undefined}>{fmtTime(dur / speed)}</span>
    </div>
  );
}

export function PlayerBar() {
  // Only what the bar shows: the four status updates a second don't redraw it.
  const p = usePlayer(useShallow((s) => ({
    current: s.current, params: s.params, info: s.info, shuffle: s.shuffle, repeat: s.repeat, loading: s.loading, state: s.status.state, buffering: s.status.buffering,
    toggleFavourite: s.toggleFavourite, toggleShuffle: s.toggleShuffle, previous: s.previous, toggle: s.toggle, next: s.next, cycleRepeat: s.cycleRepeat, setParams: s.setParams,
  })));
  const go = useUi((s) => s.go);
  const playing = p.state === "playing";
  const t = p.current;
  const vol = p.params.muted ? 0 : p.params.volume;
  const VolIcon = vol === 0 ? VolumeX : vol < 0.5 ? Volume1 : Volume2;

  return (
    <footer className="app-sheet app-bar mx-3.5 my-3.5 grid h-[94px] shrink-0 grid-cols-[minmax(190px,1fr)_minmax(290px,1.3fr)_312px] items-center gap-6 px-5">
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
              <div className="truncate text-[12.5px] text-white/70">{t.artist ?? t.scUser ?? "Unknown artist"}</div>
            </div>
            <button className={`icon-btn shrink-0 ${t.favourite ? "text-rose-400" : ""}`} aria-label="Favourite" onClick={() => p.toggleFavourite(t.id)}>
              <Heart className="h-4 w-4" fill={t.favourite ? "currentColor" : "none"} />
            </button>
          </>
        ) : (
          <span className="text-[13px] text-white/60">Pick something to play</span>
        )}
      </div>

      <div className="flex flex-col items-center gap-1.5">
        <div className="flex items-center gap-2">
          <button className={`icon-btn ${p.shuffle ? "icon-on" : ""}`} aria-pressed={p.shuffle} aria-label="Shuffle" onClick={p.toggleShuffle}><Shuffle className="h-4 w-4" /></button>
          <button className="icon-btn" aria-label="Previous" onClick={p.previous}><SkipBack className="h-[18px] w-[18px]" fill="currentColor" /></button>
          <button
            className="play-btn mx-2 h-11 w-11"
            aria-label={playing ? "Pause" : "Play"}
            onClick={p.toggle}
          >
            {p.loading || p.buffering && playing ? <Loader2 className="h-5 w-5 animate-spin" /> : playing ? <Pause className="h-5 w-5" fill="currentColor" /> : <Play className="ml-0.5 h-5 w-5" fill="currentColor" />}
          </button>
          <button className="icon-btn" aria-label="Next" onClick={() => p.next()}><SkipForward className="h-[18px] w-[18px]" fill="currentColor" /></button>
          <button className={`icon-btn ${p.repeat !== "off" ? "icon-on" : ""}`} aria-label={`Repeat ${p.repeat}`} onClick={p.cycleRepeat}>
            {p.repeat === "one" ? <Repeat1 className="h-4 w-4" /> : <Repeat className="h-4 w-4" />}
          </button>
        </div>
        <ProgressBar />
      </div>

      <div className="flex flex-col gap-1.5">
        <SpeedStrip />
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-0.5">
            <button
              className={`chip h-7 gap-1.5 ${p.params.bypass ? "chip-on" : ""}`}
              aria-pressed={p.params.bypass}
              title={p.params.bypass ? "Hearing the original audio. Click to hear your sound again." : "Compare with the original audio"}
              onClick={() => p.setParams({ bypass: !p.params.bypass })}
            >
              <AudioLines className="h-3.5 w-3.5" />{p.params.bypass ? "Original" : "A/B"}
            </button>
            <BlendButton />
            <LoopClip />
            <QueueButton />
          </div>
          <div className="flex w-[108px] items-center gap-1">
            <button className="icon-btn h-8 w-8 shrink-0" aria-label={p.params.muted ? "Unmute" : "Mute"} onClick={() => p.setParams({ muted: !p.params.muted })}>
              <VolIcon className="h-4 w-4" />
            </button>
            <Slider label="Volume" min={0} max={1} step={0.01} value={vol} onChange={(v) => p.setParams({ volume: v, muted: false })} />
          </div>
          <button className="icon-btn h-8 w-8" aria-label="Now Playing" onClick={() => go({ name: "nowplaying" })}><Maximize2 className="h-4 w-4" /></button>
        </div>
      </div>
    </footer>
  );
}

function QueueButton() {
  const open = useUi((s) => s.queueOpen);
  return <button className={`icon-btn ${open ? "icon-on" : ""}`} aria-pressed={open} aria-label="Queue" title="Queue (Q)" onClick={() => useUi.setState((s) => ({ queueOpen: !s.queueOpen }))}><ListOrdered className="h-4 w-4" /></button>;
}

/** Speed, always at hand: slider with snap points, pitch lock, and a panel for the rest. */
function SpeedStrip() {
  const speed = usePlayer((s) => s.params.speed);
  const preserve = usePlayer((s) => s.params.preservePitch);
  const locked = usePlayer((s) => !!s.info?.locked);
  const lockReason = usePlayer((s) => s.info?.lockReason);
  const setParams = usePlayer((s) => s.setParams);
  const id = usePlayer((s) => s.current?.id);
  const title = usePlayer((s) => s.current?.title);
  const remember = useUi((s) => s.settings.rememberSongSound);
  const go = useUi((s) => s.go);
  const [open, setOpen] = useState(false);
  const [own, setOwn] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const free = useRef(false);
  useEffect(() => { setOwn(hasOwnSound(id)); return onSongSound(() => setOwn(hasOwnSound(id))); }, [id]);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc); };
  }, [open]);

  const shown = locked ? 1 : speed;
  const pct = (v: number) => ((toPos(v) + 1) / 2) * 100;
  const at = pct(shown);
  return (
    <div ref={ref} className="relative flex h-9 items-center gap-2" title={locked ? lockReason ?? undefined : undefined}>
      <button
        className={`icon-btn h-8 w-8 shrink-0 ${preserve ? "text-accent2" : "text-white/70"}`}
        disabled={locked} aria-pressed={preserve} aria-label="Keep the pitch when the speed changes"
        title={preserve ? "Pitch is locked: the key stays the same at any speed" : "Pitch follows speed, like a record. Click to lock it."}
        onClick={() => setParams({ preservePitch: !preserve })}
      >
        {preserve ? <Lock className="h-3.5 w-3.5" /> : <Music className="h-3.5 w-3.5" />}
      </button>
      <div className="relative flex-1" onPointerDown={(e) => { free.current = e.shiftKey; }} onPointerMove={(e) => { free.current = e.shiftKey; }}
        onDoubleClick={() => !locked && setParams({ speed: 1 })} onWheel={(e) => !locked && setParams({ speed: speed + (e.deltaY < 0 ? 0.01 : -0.01) })}>
        <input type="range" className="slider centred" aria-label="Playback speed" aria-valuetext={fmtSpeed(shown)} disabled={locked}
          min={-1} max={1} step={0.001} value={toPos(shown)}
          style={{ ["--from" as string]: `${Math.min(50, at)}%`, ["--to" as string]: `${Math.max(50, at)}%` }}
          onChange={(e) => setParams({ speed: snap(fromPos(parseFloat(e.target.value)), free.current) })}
          onKeyDown={(e) => {
            const d = e.key === "ArrowRight" || e.key === "ArrowUp" ? 0.01 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -0.01 : 0;
            if (d) { e.preventDefault(); setParams({ speed: speed + d }); }
          }} />
        <div className="speed-ticks" aria-hidden>{SNAPS.map((s) => <i key={s} className={Math.abs(s - shown) < 0.004 ? "now" : ""} style={{ left: `${pct(s)}%` }} />)}</div>
      </div>
      <button onClick={() => setOpen((o) => !o)} aria-expanded={open} title="Packs, pitch and what this song remembers"
        className={`flex h-8 w-[76px] shrink-0 items-center justify-center gap-1 rounded-full border font-display text-[13px] font-semibold tabular-nums transition-colors ${shown !== 1 ? "border-accent/50 bg-accent/20 text-white" : "border-white/10 text-white/80 hover:text-white"}`}>
        {fmtSpeed(shown)}<ChevronUp className={`h-3 w-3 transition-transform ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <div className="popover absolute bottom-11 right-0 z-50 w-[340px] rounded-2xl p-4 shadow-glass" role="dialog" aria-label="Speed and sound">
          {locked ? (
            <p className="text-[12.5px] leading-relaxed text-white/70">{lockReason}</p>
          ) : (
            <>
              <div className="flex flex-wrap gap-1.5">{SNAPS.map((s) => <button key={s} className={`chip ${Math.abs(speed - s) < 0.004 ? "chip-on" : ""}`} onClick={() => setParams({ speed: s })}>{fmtSpeed(s)}</button>)}</div>
              <label className="mt-3 flex cursor-pointer items-center justify-between border-t border-white/[0.08] pt-3 text-[13px]">
                <span>Keep the pitch<span className="block text-[12px] text-white/65">{preserve ? "Same key at any speed" : "Pitch follows speed, like a record"}</span></span>
                <Toggle label="Keep the pitch" on={preserve} onChange={(v) => setParams({ preservePitch: v })} />
              </label>
              <div className="mt-3 border-t border-white/[0.08] pt-3">
                <div className="label mb-2">Packs</div>
                <Suspense fallback={null}><SoundPresets compact /></Suspense>
              </div>
              {remember && id != null && (
                <div className="mt-3 flex items-center gap-3 border-t border-white/[0.08] pt-3 text-[12.5px] text-white/70">
                  <span className="min-w-0 flex-1">{own ? <>Remembered for <span className="text-white">{title}</span></> : "Change the speed or pack and this song remembers it."}</span>
                  {own && <button className="chip h-6 px-2" onClick={() => forgetSound(id)}>Forget</button>}
                </div>
              )}
              <button className="mt-3 text-[12.5px] font-medium text-accent2 hover:underline" onClick={() => { setOpen(false); go({ name: "viral" }); }}>All sound settings</button>
            </>
          )}
        </div>
      )}
    </div>
  );
}
