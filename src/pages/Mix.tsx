// Mixer: put songs, or parts of them, after and on top of each other, and save the result as a
// new song. The timeline shows exactly what will be drawn.
import { ArrowDown, ArrowUp, Dices, Layers, Loader2, Play, Plus, Search, Sparkles, Trash2, Wand2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, on, type Track } from "../lib/api";
import { count, fmtSpeed, fmtTime } from "../lib/format";
import { EMPTY_MIX, mixBpm, mixLength, place, toRender, type MixPart, type MixProject, type Placed } from "../lib/mix";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Empty, hashHue, PageHeader, Slider, Toggle } from "../components/ui";

const LENGTHS = [15, 30, 60];
let keys = 0;
const newKey = () => `${Date.now().toString(36)}-${keys++}`;

const project = (): MixProject => ({ ...EMPTY_MIX, ...useUi.getState().settings.mix });
const save = (m: MixProject) => useUi.getState().setSetting("mix", m);

async function partFrom(t: Track, kind: "main" | "random" | "whole", secs: number): Promise<MixPart> {
  const c = await api.mixCut(t.id, kind, secs);
  return { key: newKey(), trackId: t.id, title: t.title, artist: t.artist ?? null, artwork: t.artwork ?? null, duration: t.duration, bpm: c.bpm, from: c.from, to: c.to, onTop: false, gain: 0 };
}

/** Add songs to the mix from anywhere in the app. */
export async function addToMix(ids: number[]) {
  const tracks = (await api.tracksByIds(ids)).filter((t) => t.source === "local");
  if (!tracks.length) { toast("Mixes are made from your own files.", "info"); return; }
  try {
    const parts: MixPart[] = [];
    for (const t of tracks.slice(0, 40)) parts.push(await partFrom(t, "main", 30));
    const m = project();
    save({ ...m, parts: [...m.parts, ...parts] });
    toast(`Added ${parts.length === 1 ? `“${parts[0].title}”` : count(parts.length, "song")} to your mix`, "success");
  } catch (e) { toast(String(e), "error", 6000); }
}

const peaksOf = new Map<number, Promise<number[]>>();
function usePeaks(id: number): number[] | null {
  const [p, set] = useState<number[] | null>(null);
  useEffect(() => {
    let live = true;
    set(null);
    if (!peaksOf.has(id)) {
      if (peaksOf.size > 40) peaksOf.clear();
      peaksOf.set(id, api.waveform(id, 480).catch(() => []));
    }
    peaksOf.get(id)!.then((x) => live && set(x));
    return () => { live = false; };
  }, [id]);
  return p;
}

/** A stretch of a song's waveform as one light SVG path. */
function Wave({ id, from, to, duration, className }: { id: number; from: number; to: number; duration: number; className?: string }) {
  const peaks = usePeaks(id);
  const d = useMemo(() => {
    if (!peaks?.length || !duration) return "";
    const a = Math.floor((from / duration) * peaks.length), b = Math.max(a + 2, Math.ceil((to / duration) * peaks.length));
    const n = Math.min(160, b - a);
    let s = "";
    for (let i = 0; i < n; i++) {
      const h = Math.max(1.5, (peaks[Math.min(peaks.length - 1, a + Math.floor((i * (b - a)) / n))] ?? 0) * 46);
      s += `M${((i + 0.5) / n) * 1000} ${25 - h / 2}v${h}`;
    }
    return s;
  }, [peaks, from, to, duration]);
  return <svg viewBox="0 0 1000 50" preserveAspectRatio="none" className={className} aria-hidden><path d={d} stroke="currentColor" strokeWidth="1.6" vectorEffect="non-scaling-stroke" fill="none" /></svg>;
}

function Timeline({ placed, length, selected, select }: { placed: Placed[]; length: number; selected: string | null; select: (k: string) => void }) {
  const lanes = Math.max(1, ...placed.map((p) => p.lane + 1));
  const step = [5, 10, 15, 30, 60, 120, 300].find((s) => length / s <= 10) ?? 600;
  const marks = Array.from({ length: Math.floor(length / step) + 1 }, (_, i) => i * step);
  // Songs after each other sit on alternating rows, so an overlap can be seen.
  const row = new Map<string, number>();
  let n = 0;
  for (const p of placed) if (p.lane === 0) row.set(p.part.key, n++ % 2);
  let main = 0;
  return (
    <div className="glass rounded-3xl p-5" role="list" aria-label="Your mix">
      <div className="relative" style={{ height: (2 + lanes - 1) * 62 }}>
        {marks.map((m) => <div key={m} className="absolute inset-y-0 w-px bg-white/[0.06]" style={{ left: `${(m / length) * 100}%` }} />)}
        {placed.map((p) => {
          if (p.lane === 0) main = row.get(p.part.key)!;
          const top = (p.lane === 0 ? main : 1 + p.lane) * 62;
          const hue = hashHue(p.part.title + p.part.trackId), on = selected === p.part.key;
          const fade = (s: number) => `${Math.min(50, (s / p.secs) * 100)}%`;
          return (
            <button key={p.part.key} role="listitem" aria-pressed={on} title={`${p.part.title}: ${fmtTime(p.part.from)} to ${fmtTime(p.part.to)} at ${fmtSpeed(p.speed)}`} onClick={() => select(p.part.key)}
              className={`absolute h-[54px] overflow-hidden rounded-xl border text-left transition-[border-color,box-shadow] ${on ? "border-white/80 shadow-[0_0_24px_-4px_hsl(var(--h)_90%_65%/0.9)]" : "border-white/15 hover:border-white/40"}`}
              style={{ ["--h" as string]: hue, left: `${(p.at / length) * 100}%`, width: `${(p.secs / length) * 100}%`, top, background: `linear-gradient(180deg, hsl(${hue} 70% 55% / .5), hsl(${hue} 75% 35% / .32))`,
                maskImage: `linear-gradient(90deg, rgb(0 0 0 / .45), #000 ${fade(p.fadeIn)}, #000 calc(100% - ${fade(p.fadeOut)}), rgb(0 0 0 / .45))` }}>
              <Wave id={p.part.trackId} from={p.part.from} to={p.part.to} duration={p.part.duration} className="absolute inset-0 h-full w-full text-white/55" />
              <span className="relative block truncate px-2.5 pt-1 text-[11.5px] font-semibold [text-shadow:0_1px_3px_rgb(0_0_0/.9)]">{p.part.title}</span>
            </button>
          );
        })}
      </div>
      <div className="relative mt-2 h-4 text-[11.5px] tabular-nums text-white/60">{marks.map((m) => <span key={m} className="absolute -translate-x-1/2 first:translate-x-0" style={{ left: `${(m / length) * 100}%` }}>{fmtTime(m)}</span>)}</div>
    </div>
  );
}

/** Drag the two ends, or the whole window, over the song's waveform. */
function Range({ part, change }: { part: MixPart; change: (from: number, to: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const drag = useRef<{ kind: "from" | "to" | "all"; x: number; from: number; to: number } | null>(null);
  const [live, setLive] = useState<[number, number] | null>(null);
  const [from, to] = live ?? [part.from, part.to];
  const at = (e: React.PointerEvent) => { const r = ref.current!.getBoundingClientRect(); return ((e.clientX - r.left) / r.width) * part.duration; };
  const move = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const by = at(e) - d.x, min = 1;
    if (d.kind === "from") setLive([Math.min(d.to - min, Math.max(0, d.from + by)), d.to]);
    else if (d.kind === "to") setLive([d.from, Math.max(d.from + min, Math.min(part.duration, d.to + by))]);
    else { const len = d.to - d.from, f = Math.min(part.duration - len, Math.max(0, d.from + by)); setLive([f, f + len]); }
  };
  const start = (kind: "from" | "to" | "all") => (e: React.PointerEvent) => { e.stopPropagation(); ref.current!.setPointerCapture(e.pointerId); drag.current = { kind, x: at(e), from: part.from, to: part.to }; };
  const end = () => { if (live) change(...live); drag.current = null; setLive(null); };
  const pct = (s: number) => `${(s / part.duration) * 100}%`;
  const keys = (kind: "from" | "to") => (e: React.KeyboardEvent) => {
    const d = e.key === "ArrowRight" ? 0.5 : e.key === "ArrowLeft" ? -0.5 : 0;
    if (!d) return;
    e.preventDefault(); e.stopPropagation();
    kind === "from" ? change(Math.min(to - 1, Math.max(0, from + d)), to) : change(from, Math.max(from + 1, Math.min(part.duration, to + d)));
  };
  const handle = "absolute inset-y-0 z-10 w-3 -translate-x-1/2 cursor-ew-resize after:absolute after:inset-y-2 after:left-1/2 after:w-1 after:-translate-x-1/2 after:rounded-full after:bg-white";
  return (
    <div>
      <div ref={ref} className="relative h-20 touch-none select-none overflow-hidden rounded-2xl bg-black/30" onPointerMove={move} onPointerUp={end} onPointerCancel={end}>
        <Wave id={part.trackId} from={0} to={part.duration} duration={part.duration} className="absolute inset-0 h-full w-full text-white/25" />
        <div className="absolute inset-y-0 cursor-grab border-x border-white/60 bg-accent/25 active:cursor-grabbing" style={{ left: pct(from), width: pct(to - from) }} onPointerDown={start("all")} />
        <div className={handle} style={{ left: pct(from) }} role="slider" tabIndex={0} aria-label="Start of the part" aria-valuemin={0} aria-valuemax={Math.round(part.duration)} aria-valuenow={Math.round(from)} aria-valuetext={fmtTime(from)} onPointerDown={start("from")} onKeyDown={keys("from")} />
        <div className={handle} style={{ left: pct(to) }} role="slider" tabIndex={0} aria-label="End of the part" aria-valuemin={0} aria-valuemax={Math.round(part.duration)} aria-valuenow={Math.round(to)} aria-valuetext={fmtTime(to)} onPointerDown={start("to")} onKeyDown={keys("to")} />
      </div>
      <div className="mt-1.5 flex justify-between text-[12px] tabular-nums text-white/65"><span>{fmtTime(from)}</span><span>{Math.round(to - from)} seconds of {fmtTime(part.duration)}</span><span>{fmtTime(to)}</span></div>
    </div>
  );
}

function AddSongs({ add, close }: { add: (t: Track) => void; close?: () => void }) {
  const [q, setQ] = useState("");
  const [rows, setRows] = useState<Track[]>([]);
  useEffect(() => {
    let live = true;
    const id = window.setTimeout(() => api.tracks({ search: q.trim() || undefined, sort: q.trim() ? "title" : "added", desc: !q.trim(), limit: 40 }).then((r) => live && setRows(r.rows.filter((t) => t.source === "local"))).catch(() => {}), q ? 120 : 0);
    return () => { live = false; window.clearTimeout(id); };
  }, [q]);
  return (
    <div className="glass flex min-h-0 flex-col rounded-3xl p-4">
      <div className="mb-2 flex items-center gap-2">
        <div className="relative flex-1"><Search className="pointer-events-none absolute left-3.5 top-3 h-4 w-4 text-white/60" /><input autoFocus className="input pl-10" placeholder="Add a song" aria-label="Find a song for the mix" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        {close && <button className="icon-btn" aria-label="Close" onClick={close}><X className="h-4 w-4" /></button>}
      </div>
      <div className="-mx-1 max-h-[330px] min-h-0 overflow-y-auto px-1">
        {rows.map((t) => (
          <button key={t.id} className="row-btn" onClick={() => add(t)}>
            <Artwork src={t.artwork} title={t.album ?? t.title} size={38} rounded="rounded-lg" />
            <span className="min-w-0 flex-1"><span className="block truncate text-[13px] font-medium">{t.title}</span><span className="block truncate text-[12px] text-white/65">{t.artist ?? "Unknown artist"}</span></span>
            {t.bpm && <span className="text-[12px] tabular-nums text-white/60">{Math.round(t.bpm)} bpm</span>}
            <Plus className="h-4 w-4 text-white/60" />
          </button>
        ))}
        {!rows.length && <p className="px-2 py-4 text-[12.5px] text-white/65">{q ? "No song found." : "Your library is empty."}</p>}
      </div>
    </div>
  );
}

export function MixPage() {
  const stored = useUi((s) => s.settings.mix);
  const m = useMemo<MixProject>(() => ({ ...EMPTY_MIX, ...stored }), [stored]);
  const set = useCallback((x: Partial<MixProject>) => save({ ...project(), ...x }), []);
  const [sel, setSel] = useState<string | null>(m.parts[0]?.key ?? null);
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState<"part" | "random" | null>(null);
  const [drawing, setDrawing] = useState<number | null>(null);
  const placed = useMemo(() => place(m), [m]);
  const length = mixLength(placed);
  const i = m.parts.findIndex((p) => p.key === sel), part = m.parts[i];
  const bpm = mixBpm(m);

  const patch = (key: string, x: Partial<MixPart>) => set({ parts: project().parts.map((p) => (p.key === key ? { ...p, ...x } : p)) });
  const guard = async (kind: "part" | "random", f: () => Promise<void>) => { setBusy(kind); try { await f(); } catch (e) { toast(String(e), "error", 6000); } finally { setBusy(null); } };
  const add = (t: Track) => guard("part", async () => { const p = await partFrom(t, "main", 30); set({ parts: [...project().parts, p] }); setSel(p.key); });
  const recut = (kind: "main" | "random" | "whole", secs: number) => part && guard("part", async () => { const c = await api.mixCut(part.trackId, kind, secs); patch(part.key, { from: c.from, to: c.to, bpm: c.bpm }); });
  const shift = (d: number) => { const l = [...m.parts]; [l[i], l[i + d]] = [l[i + d], l[i]]; set({ parts: l }); };
  const surprise = () => guard("random", async () => {
    const ids = await api.trackIds({ sort: "title" });
    if (!ids.length) throw "Add some songs to your library first.";
    // One random song, and others that go with it, each cut somewhere random.
    const seed = ids[Math.floor(Math.random() * ids.length)];
    const others = (await api.radio(seed, [], 14)).map((p) => p.track).sort(() => Math.random() - 0.5).slice(0, 5);
    const first = (await api.track(seed))!;
    const parts: MixPart[] = [];
    for (const t of [first, ...others]) if (t.source === "local" && t.duration > 20) parts.push(await partFrom(t, "random", 20));
    if (!parts.length) throw "There aren't enough songs on your computer for a random mix.";
    set({ parts });
    setSel(parts[0].key);
  });
  const make = async () => {
    setDrawing(0);
    const un = await on<number>("mix-progress", setDrawing);
    try {
      const fmt = useUi.getState().settings.downloadFormat;
      const id = await api.mixMake(m.name, toRender(m, placed), fmt === "original" ? "mp3" : fmt);
      useUi.getState().bumpLibrary();
      toast(`“${m.name}” is in your library`, "success");
      await usePlayer.getState().playTracks([id]);
    } catch (e) { toast(String(e), "error", 8000); } finally { un(); setDrawing(null); }
  };

  return (
    <>
      <PageHeader title="Mixer" subtitle="Put songs, or just their best parts, into one">
        <button className="btn h-10" disabled={busy != null} onClick={surprise}>{busy === "random" ? <Loader2 className="h-4 w-4 animate-spin" /> : <Dices className="h-4 w-4" />} Random mix</button>
        {m.parts.length > 0 && <button className="btn-primary h-10 px-5" disabled={drawing != null} onClick={make}>{drawing != null ? <><Loader2 className="h-4 w-4 animate-spin" /> {Math.round(drawing * 100)}%</> : <><Wand2 className="h-4 w-4" /> Make and play</>}</button>}
      </PageHeader>
      <div className="-mx-2 min-h-0 flex-1 overflow-y-auto px-2 pb-4">
        {!m.parts.length ? (
          <div className="grid gap-5 min-[1150px]:grid-cols-[1fr_380px]">
            <Empty icon={<Layers className="h-7 w-7" />} title="Start with a song" body="Pick a few songs. Each comes in with its chorus or main part, on the beat, and you can change any of it." action={<button className="btn" onClick={surprise} disabled={busy != null}><Dices className="h-4 w-4" /> Surprise me with a random mix</button>} />
            <AddSongs add={add} />
          </div>
        ) : (
          <div className="space-y-5">
            <Timeline placed={placed} length={length} selected={sel} select={setSel} />
            <div className="flex flex-wrap items-center gap-x-6 gap-y-3 px-1 text-[13px]">
              <input className="input h-9 w-[190px] font-medium" aria-label="Name of the mix" value={m.name} maxLength={80} onChange={(e) => set({ name: e.target.value })} />
              <span className="tabular-nums text-white/70">{fmtTime(length)}</span>
              <label className="flex cursor-pointer items-center gap-2.5"><Toggle label="Match the beat" on={m.matchBeats} onChange={(v) => set({ matchBeats: v })} />Match the beat{m.matchBeats && bpm ? <span className="text-white/65">{Math.round(bpm)} bpm</span> : null}</label>
              <label className={`flex cursor-pointer items-center gap-2.5 ${m.matchBeats ? "" : "opacity-45"}`}><Toggle label="Keep the pitch" on={m.keepPitch} onChange={(v) => set({ keepPitch: v })} />Keep the pitch</label>
              <label className="flex items-center gap-3">Overlap<span className="w-28"><Slider label="Seconds parts overlap" min={0} max={12} step={1} value={m.overlap} onChange={(v) => set({ overlap: v })} /></span><span className="w-8 tabular-nums text-white/70">{m.overlap} s</span></label>
              <span className="ml-auto flex gap-2"><button className="btn" onClick={() => setAdding((x) => !x)}><Plus className="h-4 w-4" /> Add a song</button><button className="btn" onClick={() => { set({ parts: [] }); setSel(null); }}>Clear</button></span>
            </div>
            <div className={`grid gap-5 ${adding ? "min-[1100px]:grid-cols-[1fr_360px]" : ""}`}>
              {part ? (
                <section className="glass rounded-3xl p-5" aria-label={`Part: ${part.title}`}>
                  <div className="mb-4 flex items-center gap-4">
                    <Artwork src={part.artwork} title={part.title} size={52} rounded="rounded-xl" />
                    <div className="min-w-0 flex-1"><h2 className="truncate font-display text-[17px] font-semibold">{part.title}</h2><p className="truncate text-[12.5px] text-white/70">{[part.artist, part.bpm && `${Math.round(part.bpm)} bpm`, placed[i] && Math.abs(placed[i].speed - 1) > 0.004 && `plays at ${fmtSpeed(placed[i].speed)}`].filter(Boolean).join(" · ")}</p></div>
                    <button className="icon-btn" aria-label="Hear this part" title="Hear this part" onClick={() => usePlayer.getState().playTracks([part.trackId], 0, part.from)}><Play className="h-4 w-4" fill="currentColor" /></button>
                    <button className="icon-btn" aria-label="Move earlier" disabled={i === 0} onClick={() => shift(-1)}><ArrowUp className="h-4 w-4 -rotate-90" /></button>
                    <button className="icon-btn" aria-label="Move later" disabled={i === m.parts.length - 1} onClick={() => shift(1)}><ArrowDown className="h-4 w-4 -rotate-90" /></button>
                    <button className="icon-btn" aria-label="Remove from the mix" onClick={() => { set({ parts: m.parts.filter((p) => p.key !== part.key) }); setSel(m.parts[i + 1]?.key ?? m.parts[i - 1]?.key ?? null); }}><Trash2 className="h-4 w-4" /></button>
                  </div>
                  <Range part={part} change={(from, to) => patch(part.key, { from, to })} />
                  <div className="mt-4 flex flex-wrap items-center gap-2">
                    {LENGTHS.map((s) => <button key={s} className="chip h-8" disabled={busy != null} onClick={() => recut("main", s)}><Sparkles className="h-3.5 w-3.5 text-accent2" /> Best {s} s</button>)}
                    <button className="chip h-8" disabled={busy != null} onClick={() => recut("random", Math.max(8, Math.round(part.to - part.from) > part.duration * 0.9 ? 30 : Math.round(part.to - part.from)))}><Dices className="h-3.5 w-3.5" /> Random part</button>
                    <button className="chip h-8" disabled={busy != null} onClick={() => recut("whole", 0)}>Whole song</button>
                    {busy === "part" && <Loader2 className="h-4 w-4 animate-spin text-white/65" />}
                  </div>
                  <div className="mt-4 flex flex-wrap items-center gap-x-8 gap-y-3 border-t border-white/[0.08] pt-4 text-[13px]">
                    <label className={`flex cursor-pointer items-center gap-2.5 ${i === 0 ? "opacity-45" : ""}`}><Toggle label="Play on top of the song before" on={part.onTop && i > 0} onChange={(v) => i > 0 && patch(part.key, { onTop: v })} />Play on top of the song before</label>
                    <label className="flex items-center gap-3">Volume<span className="w-36"><Slider label="Volume of this part" min={-18} max={6} step={0.5} value={part.gain} onChange={(v) => patch(part.key, { gain: v })} /></span><span className="w-14 tabular-nums text-white/70">{part.gain > 0 ? "+" : ""}{part.gain} dB</span></label>
                  </div>
                </section>
              ) : <p className="px-1 text-[13px] text-white/65">Choose a part of the timeline to change it.</p>}
              {adding && <AddSongs add={add} close={() => setAdding(false)} />}
            </div>
          </div>
        )}
      </div>
    </>
  );
}
