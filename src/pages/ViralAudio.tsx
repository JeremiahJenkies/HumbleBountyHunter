// Viral Audio: TikTok-style Audio Packs (speed + pitch + tone + effects), each fully editable.
// Every control drives the Rust engine; this page only chooses parameter values.
import { AudioLines, Check, Disc3, Heart, Link2, Pause, RotateCcw, Save, Search, Sparkles, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api, type AudioParams, type Playlist } from "../lib/api";
import { activeEq, BUILTIN_PACKS, usePackUi, matchPack, PACK_CATEGORIES, PACK_FAMILIES, snapshotPack, type AudioPack } from "../lib/packs";
import { applyPack as put } from "../lib/applyPack";
import { startPreview, stopPreview } from "../lib/packPreview";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { PageHeader, Slider, Toggle } from "../components/ui";

/** Short labels for what a pack changes. */
function packTags({ params: p, eq }: AudioPack): string[] {
  const n = (k: keyof AudioParams) => (typeof p[k] === "number" ? (p[k] as number) : null);
  const t: string[] = eq ? ["EQ"] : [];
  const speed = n("speed");
  if (speed != null && speed !== 1) t.push(`${speed.toFixed(2)}x`);
  const st = n("semitones");
  if (st) t.push(`${st > 0 ? "+" : ""}${st} st`);
  if (n("autopanRate")) t.push("8D");
  if (n("tapeStopOnPause")) t.push("Tape stop");
  if (n("glitchRate")) t.push("Glitch");
  if (n("reverseMix")) t.push("Reverse");
  const mk = n("modKind");
  if (mk) t.push(["", "Chorus", "Flanger", "Tremolo"][mk]);
  if (n("delayMix")) t.push("Echo");
  if (n("wow")) t.push("Wobble");
  if (n("vinylNoise")) t.push("Crackle");
  if (n("satDrive")) t.push("Saturation");
  const bass = n("bassDb");
  if (bass && bass > 0) t.push(`Bass +${bass}`);
  if (n("reverbMix")) t.push("Reverb");
  const w = n("width");
  if (w != null && w !== 1) t.push(w === 0 ? "Mono" : w > 1 ? "Wide" : "Narrow");
  const lp = n("lowpassHz");
  if (lp && lp < 19000) t.push("Muffled");
  const tr = n("trebleDb");
  if (tr && tr > 0) t.push("Bright");
  return t.slice(0, 4);
}

/** Choose a pack for real: any preview ends first, so your own EQ is what gets kept. */
const applyPack = (p: AudioPack, intensity = 1) => { stopPreview(); put(p, intensity); };

const pct = (v: number) => `${Math.round(v * 100)}%`;
const db = (v: number) => `${v > 0 ? "+" : ""}${v.toFixed(1)} dB`;

export function ViralAudioPage() {
  const params = usePlayer((s) => s.params);
  const setParams = usePlayer((s) => s.setParams);
  const locked = usePlayer((s) => !!s.info?.locked);
  const { settings, setSetting } = useUi();
  const { packId, intensity } = usePackUi();
  const [filter, setFilter] = useState<string>("All");
  const [q, setQ] = useState("");
  const [saving, setSaving] = useState<string | null>(null);
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  useEffect(() => { api.playlists().then(setPlaylists).catch(() => {}); return stopPreview; }, []);

  const packs = useMemo(() => [...settings.customPacks, ...BUILTIN_PACKS], [settings.customPacks]);
  const matched = matchPack(params, packs);
  const current = packs.find((p) => p.id === packId) ?? packs.find((p) => p.id === matched) ?? null;
  const edited = current && intensity === 1 && matched !== current.id;
  const favs = new Set(settings.favouritePacks);

  const shown = packs.filter((p) => {
    if (q && !`${p.name} ${p.desc} ${p.category}`.toLowerCase().includes(q.toLowerCase())) return false;
    if (filter === "Favourites") return favs.has(p.id);
    if (filter === "My packs") return !!p.custom;
    return filter === "All" || p.category === filter;
  });
  const groups = filter === "All" && !q
    ? [["Favourites", shown.filter((p) => favs.has(p.id))] as const, ["My packs", shown.filter((p) => p.custom)] as const, ...PACK_CATEGORIES.map((c) => [c, shown.filter((p) => p.category === c && !p.custom)] as const)]
    : [[filter, shown] as const];
  // Without a search, packs that only differ in strength share one card.
  const grouped = !q && filter !== "Favourites" && filter !== "My packs";
  const folded = new Set(PACK_FAMILIES.flatMap((f) => f.steps.slice(1).map(([id]) => id)));

  const toggleFav = (id: string) =>
    setSetting("favouritePacks", favs.has(id) ? settings.favouritePacks.filter((x) => x !== id) : [...settings.favouritePacks, id]);

  const saveCustom = (name: string) => {
    const id = `custom-${Date.now().toString(36)}`;
    const eq = activeEq(params);
    const pack: AudioPack = { id, name, category: "My packs", ...(eq ? { eq } : {}), desc: current ? `Based on ${current.name}` : "Custom sound", params: snapshotPack(params), custom: true, basedOn: current?.id };
    setSetting("customPacks", [pack, ...settings.customPacks]);
    usePackUi.setState({ packId: id, intensity: 1 });
    setSaving(null);
    toast(`Saved “${name}”${eq ? " with your equalizer" : ""}`, "info", 2000);
  };
  const deleteCustom = (id: string) => {
    setSetting("customPacks", settings.customPacks.filter((p) => p.id !== id));
    setSetting("favouritePacks", settings.favouritePacks.filter((x) => x !== id));
    const links = Object.fromEntries(Object.entries(settings.playlistPacks).filter(([, v]) => v !== id));
    setSetting("playlistPacks", links);
  };
  const linkPlaylist = (playlistId: string) => {
    if (!current) return;
    setSetting("playlistPacks", { ...settings.playlistPacks, [playlistId]: current.id });
    toast(`“${current.name}” will play with ${playlists.find((p) => String(p.id) === playlistId)?.name ?? "that playlist"}`, "info", 2500);
  };

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Viral Audio" subtitle="Speed, pitch and effects in one tap. Rest on a pack to hear it first.">
        <button className={`chip gap-1.5 ${params.bypass ? "chip-on" : ""}`} aria-pressed={params.bypass} onClick={() => setParams({ bypass: !params.bypass })}>
          <AudioLines className="h-3.5 w-3.5" /> {params.bypass ? "Hearing original" : "Compare original"}
        </button>
      </PageHeader>
      {locked && <div className="mb-4 rounded-2xl bg-white/[0.04] p-3 text-[12.5px] text-white/[0.72]">This track's licence doesn't allow changes, so packs are bypassed while it plays.</div>}

      {/* Current pack */}
      <div className="glass relative mb-5 overflow-hidden rounded-3xl p-6">
        <div className="pointer-events-none absolute -right-20 -top-24 h-64 w-64 rounded-full bg-accent/20 blur-3xl" />
        <div className="relative flex flex-wrap items-center gap-5">
          <div className="grid h-14 w-14 place-items-center rounded-2xl bg-gradient-to-br from-accent to-accent2 shadow-glow"><Sparkles className="h-6 w-6" /></div>
          <div className="min-w-[200px] flex-1">
            <div className="text-[11.5px] uppercase tracking-wider text-white/65">{current ? current.category : "No pack"}</div>
            <div className="font-display text-[22px] font-semibold">
              {params.bypass ? "Original Audio" : current ? current.name : "Custom sound"}
              {edited && <span className="ml-2 align-middle text-[12px] font-normal text-white/65">edited</span>}
            </div>
            <div className="text-[12.5px] text-white/65">{current?.desc ?? "Pick a pack below, then fine-tune it."}</div>
          </div>
          <div className="w-[240px]">
            <div className="mb-1 flex justify-between text-[12px] text-white/[0.72]"><span>Intensity</span><span className="tabular-nums text-white/85">{pct(intensity)}</span></div>
            <Slider label="Pack intensity" min={0} max={1.5} step={0.05} value={intensity} onChange={(v) => current && applyPack(current, v)} disabled={!current} />
          </div>
          <div className="flex flex-wrap gap-2">
            <button className="btn" disabled={!current} onClick={() => current && applyPack(current, 1)}><RotateCcw className="h-4 w-4" /> Reset to pack</button>
            <button className="btn" onClick={() => setSaving(current ? `${current.name} (mine)` : "My sound")}><Save className="h-4 w-4" /> Save as my pack</button>
            {current && (
              <select className="input h-9 w-auto rounded-xl text-[12.5px]" value="" aria-label="Link this pack to a playlist" onChange={(e) => e.target.value && linkPlaylist(e.target.value)}>
                <option value="">Link to playlist…</option>
                {playlists.map((p) => <option key={p.id} value={String(p.id)}>{settings.playlistPacks[String(p.id)] === current.id ? "✓ " : ""}{p.name}</option>)}
              </select>
            )}
          </div>
        </div>
        {saving != null && (
          <form className="relative mt-4 flex gap-2" onSubmit={(e) => { e.preventDefault(); if (saving.trim()) saveCustom(saving.trim()); }}>
            <input autoFocus className="input flex-1" value={saving} onChange={(e) => setSaving(e.target.value)} aria-label="Pack name" maxLength={40} />
            <button className="btn-primary" type="submit"><Check className="h-4 w-4" /> Save</button>
            <button className="btn" type="button" onClick={() => setSaving(null)}>Cancel</button>
          </form>
        )}
      </div>

      <PackEditor params={params} setParams={setParams} />

      {/* Library */}
      <div className="mb-4 mt-6 flex flex-wrap items-center gap-2">
        {["All", "Favourites", "My packs", ...PACK_CATEGORIES].map((c) => (
          <button key={c} className={`chip ${filter === c ? "chip-on" : ""}`} onClick={() => setFilter(c)}>{c}</button>
        ))}
        <label className="ml-auto flex cursor-pointer items-center gap-2 text-[12.5px] text-white/75" title="Rest the pointer on a pack while music plays to hear it">Hear on hover <Toggle label="Hear packs on hover" on={settings.previewPacks} onChange={(x) => { stopPreview(); setSetting("previewPacks", x); }} /></label>
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-white/60" />
          <input className="input h-9 w-[220px] pl-9" placeholder={`Search ${packs.length} packs`} value={q} onChange={(e) => setQ(e.target.value)} aria-label="Search packs" />
        </div>
      </div>
      {groups.map(([title, all]) => [title, grouped && title !== "Favourites" && title !== "My packs" ? all.filter((p) => !folded.has(p.id)) : all] as const).filter(([, list]) => list.length).map(([title, list]) => (
        <section key={title} className="mb-6">
          <h2 className="section-title mb-3">{title} <span className="text-[12px] font-normal text-white/60">{list.length}</span></h2>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
            {list.map((p) => {
              const family = grouped && title !== "Favourites" ? PACK_FAMILIES.find((f) => f.steps[0][0] === p.id) : undefined;
              const common = { packs, chosen: params.bypass ? null : matched ?? packId, favs, toggleFav, preview: settings.previewPacks };
              return family ? <FamilyCard key={p.id} family={family} {...common} />
                : <PackCard key={p.id} p={p} {...common} onDelete={p.custom ? () => deleteCustom(p.id) : undefined} linked={Object.values(settings.playlistPacks).includes(p.id)} />;
            })}
          </div>
        </section>
      ))}
      {!shown.length && <div className="py-10 text-center text-[13px] text-white/65">No packs match.</div>}
    </div>
  );
}

interface CardProps { packs: AudioPack[]; chosen: string | null; favs: Set<string>; toggleFav: (id: string) => void; preview: boolean }
const cardClass = (on: boolean) => `group relative rounded-2xl border p-4 transition-colors ${on ? "border-accent2/70 bg-accent/20" : "border-white/[0.09] bg-white/[0.035] hover:bg-white/[0.07]"}`;
const hover = (p: AudioPack, on: boolean) => (on ? { onPointerEnter: () => startPreview(p), onPointerLeave: stopPreview } : {});

function CardTop({ name, p, on, favs, toggleFav, onDelete }: { name: string; p: AudioPack; on: boolean; favs: Set<string>; toggleFav: (id: string) => void; onDelete?: () => void }) {
  const fav = favs.has(p.id);
  return (
    <div className="flex items-start justify-between gap-2">
      <div className="flex min-w-0 items-center gap-1.5 text-[14px] font-semibold"><span className="truncate">{name}</span>{on && <Check className="h-4 w-4 shrink-0 text-accent2" aria-label="On now" />}</div>
      <div className="-mr-1.5 -mt-1 flex gap-0.5">
        {onDelete && <button className="icon-btn h-7 w-7 opacity-0 group-hover:opacity-100 focus-visible:opacity-100" aria-label={`Delete ${p.name}`} onClick={(e) => { e.stopPropagation(); onDelete(); }}><Trash2 className="h-3.5 w-3.5" /></button>}
        <button className={`icon-btn h-7 w-7 ${fav ? "text-rose-400" : "text-white/60"}`} aria-pressed={fav} aria-label={`Favourite ${p.name}`} onClick={(e) => { e.stopPropagation(); toggleFav(p.id); }}>
          <Heart className="h-3.5 w-3.5" fill={fav ? "currentColor" : "none"} />
        </button>
      </div>
    </div>
  );
}
const Tags = ({ p }: { p: AudioPack }) => <div className="mt-3 flex flex-wrap gap-1">{packTags(p).map((t) => <span key={t} className="rounded-full bg-white/[0.08] px-2 py-0.5 text-[11.5px] text-white/75">{t}</span>)}</div>;

function PackCard({ p, chosen, favs, toggleFav, preview, onDelete, linked }: CardProps & { p: AudioPack; onDelete?: () => void; linked: boolean }) {
  const on = chosen === p.id;
  return (
    <div role="button" tabIndex={0} aria-pressed={on} onClick={() => applyPack(p)} onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && applyPack(p)} {...hover(p, preview)} className={`cursor-pointer ${cardClass(on)}`}>
      <CardTop name={p.name} p={p} on={on} favs={favs} toggleFav={toggleFav} onDelete={onDelete} />
      <div className="mt-0.5 text-[12px] leading-snug text-white/65">{p.desc}</div>
      <Tags p={p} />
      {linked && <Link2 className="absolute bottom-3 right-3 h-3.5 w-3.5 text-accent2" aria-label="Linked to a playlist" />}
    </div>
  );
}

/** Packs that are one idea at different strengths: pick the strength on the card. */
function FamilyCard({ family, packs, chosen, favs, toggleFav, preview }: CardProps & { family: (typeof PACK_FAMILIES)[number] }) {
  const steps = family.steps.map(([id, label]) => ({ p: packs.find((x) => x.id === id)!, label })).filter((x) => x.p);
  const active = steps.findIndex((s) => s.p.id === chosen);
  const [step, setStep] = useState(Math.max(0, active));
  useEffect(() => { if (active >= 0) setStep(active); }, [active]);
  const cur = steps[step].p;
  const on = active >= 0;
  return (
    <div role="button" tabIndex={0} aria-pressed={on} onClick={() => applyPack(cur)} onKeyDown={(e) => e.key === "Enter" && e.target === e.currentTarget && applyPack(cur)} {...hover(cur, preview)} className={`cursor-pointer ${cardClass(on)}`}>
      <CardTop name={family.name} p={cur} on={on} favs={favs} toggleFav={toggleFav} />
      <div className="mt-0.5 text-[12px] leading-snug text-white/65">{family.desc}</div>
      <div className="mt-3 flex rounded-full bg-black/30 p-0.5" role="radiogroup" aria-label={`${family.name} strength`} onClick={(e) => e.stopPropagation()}>
        {steps.map((s, i) => (
          <button key={s.p.id} role="radio" aria-checked={step === i} title={s.p.desc} className={`h-6 min-w-0 flex-1 truncate rounded-full px-1.5 text-[11.5px] font-medium transition-colors ${step === i ? "bg-white/20 text-white" : "text-white/70 hover:text-white"}`}
            onPointerEnter={() => preview && startPreview(s.p)} onClick={() => { setStep(i); applyPack(s.p); }}>{s.label}</button>
        ))}
      </div>
    </div>
  );
}

function Ctl({ label, value, children }: { label: string; value: string; children: ReactNode }) {
  return (
    <div>
      <div className="mb-1 flex justify-between text-[12px] text-white/[0.72]"><span>{label}</span><span className="tabular-nums text-white/85">{value}</span></div>
      {children}
    </div>
  );
}

/** Every pack control. Editing here changes the live sound; save it as a pack to keep it. */
function PackEditor({ params: p, setParams }: { params: AudioParams; setParams: (x: Partial<AudioParams>) => void }) {
  const [open, setOpen] = useState(false);
  const logHz = (v: number, lo: number, hi: number) => Math.log(v / lo) / Math.log(hi / lo);
  return (
    <div className="glass rounded-3xl p-6">
      <div className="mb-4 flex items-center justify-between">
        <h2 className="section-title">Fine-tune</h2>
        <button className="chip" onClick={() => setOpen(!open)}>{open ? "Fewer controls" : "All effects"}</button>
      </div>
      <div className="grid grid-cols-2 gap-x-8 gap-y-4 lg:grid-cols-4">
        <Ctl label="Speed" value={`${p.speed.toFixed(2)}x`}><Slider label="Speed" min={0.5} max={2} step={0.01} value={p.speed} onChange={(v) => setParams({ speed: v })} /></Ctl>
        <Ctl label="Pitch" value={`${p.semitones > 0 ? "+" : ""}${p.semitones.toFixed(1)} st`}><Slider label="Pitch" min={-12} max={12} step={0.5} value={p.semitones} onChange={(v) => setParams({ semitones: v })} /></Ctl>
        <Ctl label="Reverb" value={pct(p.reverbMix)}><Slider label="Reverb" min={0} max={1} step={0.01} value={p.reverbMix} onChange={(v) => setParams({ reverbMix: v })} /></Ctl>
        <div className="flex items-center justify-between">
          <div><div className="text-[12.5px] font-medium">Keep original key</div><div className="text-[11.5px] text-white/65">Off: pitch follows speed</div></div>
          <Toggle label="Preserve pitch" on={p.preservePitch} onChange={(v) => setParams({ preservePitch: v })} />
        </div>
        <Ctl label="Bass" value={db(p.bassDb)}><Slider label="Bass" min={-12} max={12} step={0.5} value={p.bassDb} onChange={(v) => setParams({ bassDb: v })} /></Ctl>
        <Ctl label="Treble" value={db(p.trebleDb)}><Slider label="Treble" min={-12} max={12} step={0.5} value={p.trebleDb} onChange={(v) => setParams({ trebleDb: v })} /></Ctl>
        <Ctl label="Saturation" value={pct(p.satDrive)}><Slider label="Saturation" min={0} max={1} step={0.01} value={p.satDrive} onChange={(v) => setParams({ satDrive: v })} /></Ctl>
        <Ctl label="Stereo width" value={p.width === 0 ? "Mono" : pct(p.width)}><Slider label="Stereo width" min={0} max={2} step={0.05} value={p.width} onChange={(v) => setParams({ width: Math.abs(v - 1) < 0.04 ? 1 : v })} /></Ctl>
      </div>
      {open && (
        <div className="mt-6 grid grid-cols-2 gap-x-8 gap-y-4 border-t border-white/[0.06] pt-6 lg:grid-cols-4">
          <Ctl label="Echo" value={pct(p.delayMix)}><Slider label="Echo amount" min={0} max={1} step={0.01} value={p.delayMix} onChange={(v) => setParams({ delayMix: v })} /></Ctl>
          <Ctl label="Echo time" value={`${Math.round(p.delayMs)} ms`}><Slider label="Echo time" min={20} max={1500} step={5} value={p.delayMs} onChange={(v) => setParams({ delayMs: v })} /></Ctl>
          <Ctl label="Echo repeats" value={pct(p.delayFeedback / 0.9)}><Slider label="Echo feedback" min={0} max={0.9} step={0.01} value={p.delayFeedback} onChange={(v) => setParams({ delayFeedback: v })} /></Ctl>
          <div className="flex items-center justify-between"><span className="text-[12.5px] font-medium">Ping-pong echo</span><Toggle label="Ping-pong" on={p.delayPingPong > 0.5} onChange={(v) => setParams({ delayPingPong: v ? 1 : 0 })} /></div>

          <div className="col-span-2">
            <div className="mb-1.5 text-[12px] text-white/[0.72]">Modulation</div>
            <div className="flex gap-1.5">{["Off", "Chorus", "Flanger", "Tremolo"].map((m, i) => <button key={m} className={`chip ${Math.round(p.modKind) === i ? "chip-on" : ""}`} onClick={() => setParams({ modKind: i })}>{m}</button>)}</div>
          </div>
          <Ctl label="Mod speed" value={`${p.modRate.toFixed(2)} Hz`}><Slider label="Modulation speed" min={0} max={1} step={0.005} value={logHz(p.modRate, 0.05, 10)} onChange={(v) => setParams({ modRate: Math.round(0.05 * Math.pow(200, v) * 100) / 100 })} /></Ctl>
          <Ctl label="Mod depth / mix" value={`${pct(p.modDepth)} · ${pct(p.modMix)}`}>
            <div className="flex gap-2"><Slider label="Modulation depth" min={0} max={1} step={0.01} value={p.modDepth} onChange={(v) => setParams({ modDepth: v })} /><Slider label="Modulation mix" min={0} max={1} step={0.01} value={p.modMix} onChange={(v) => setParams({ modMix: v })} /></div>
          </Ctl>

          <Ctl label="Tape wobble" value={pct(p.wow)}><Slider label="Wow and flutter" min={0} max={1} step={0.01} value={p.wow} onChange={(v) => setParams({ wow: v })} /></Ctl>
          <Ctl label="Vinyl crackle" value={pct(p.vinylNoise)}><Slider label="Vinyl crackle" min={0} max={1} step={0.01} value={p.vinylNoise} onChange={(v) => setParams({ vinylNoise: v })} /></Ctl>
          <Ctl label="Reverse" value={pct(p.reverseMix)}><Slider label="Reverse amount" min={0} max={1} step={0.01} value={p.reverseMix} onChange={(v) => setParams({ reverseMix: v })} /></Ctl>
          <Ctl label="Reverse slice" value={`${Math.round(p.reverseMs)} ms`}><Slider label="Reverse slice" min={100} max={2000} step={10} value={p.reverseMs} onChange={(v) => setParams({ reverseMs: v })} /></Ctl>

          <Ctl label="Glitch" value={p.glitchRate ? `${p.glitchRate.toFixed(1)} / s` : "Off"}><Slider label="Glitch rate" min={0} max={4} step={0.1} value={p.glitchRate} onChange={(v) => setParams({ glitchRate: v })} /></Ctl>
          <Ctl label="Glitch slice" value={`${Math.round(p.glitchMs)} ms`}><Slider label="Glitch slice" min={20} max={500} step={5} value={p.glitchMs} onChange={(v) => setParams({ glitchMs: v })} /></Ctl>
          <Ctl label="8D" value={p.autopanRate ? `${p.autopanRate.toFixed(2)} Hz` : "Off"}><Slider label="8D speed" min={0} max={0.5} step={0.01} value={p.autopanRate} onChange={(v) => setParams({ autopanRate: v < 0.02 ? 0 : v })} /></Ctl>
          <Ctl label="Room size" value={pct(p.reverbSize)}><Slider label="Room size" min={0} max={1} step={0.01} value={p.reverbSize} onChange={(v) => setParams({ reverbSize: v })} /></Ctl>

          <Ctl label="Muffle (low-pass)" value={p.lowpassHz >= 19000 ? "Off" : `${Math.round(p.lowpassHz)} Hz`}><Slider label="Low-pass" min={0} max={1} step={0.005} value={logHz(p.lowpassHz, 200, 20000)} onChange={(v) => setParams({ lowpassHz: v > 0.985 ? 20000 : Math.round(200 * Math.pow(100, v)) })} /></Ctl>
          <Ctl label="Thin (high-pass)" value={p.highpassHz <= 25 ? "Off" : `${Math.round(p.highpassHz)} Hz`}><Slider label="High-pass" min={0} max={1} step={0.005} value={logHz(p.highpassHz, 20, 2000)} onChange={(v) => setParams({ highpassHz: v < 0.015 ? 20 : Math.round(20 * Math.pow(100, v)) })} /></Ctl>
          <div className="flex items-center justify-between gap-2">
            <div><div className="text-[12.5px] font-medium">Tape stop on pause</div><div className="text-[11.5px] text-white/65">Pausing winds down like a tape deck</div></div>
            <Toggle label="Tape stop on pause" on={p.tapeStopOnPause > 0.5} onChange={(v) => setParams({ tapeStopOnPause: v ? 1 : 0 })} />
          </div>
          <Ctl label="Tape stop length" value={`${p.tapeStopSecs.toFixed(1)} s`}>
            <div className="flex items-center gap-2">
              <Slider label="Tape stop length" min={0.2} max={3} step={0.1} value={p.tapeStopSecs} onChange={(v) => setParams({ tapeStopSecs: v })} />
              <button className="icon-btn h-8 w-8 shrink-0" title="Tape stop now" aria-label="Tape stop now" onClick={() => api.tapeStop()}><Pause className="h-4 w-4" /></button>
            </div>
          </Ctl>
        </div>
      )}
      <div className="mt-4 flex items-center gap-2 text-[11.5px] text-white/60"><Disc3 className="h-3.5 w-3.5" /> Effects are bypassed on tracks whose licence forbids changes and whenever Original Audio is on.</div>
    </div>
  );
}
