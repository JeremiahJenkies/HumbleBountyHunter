// Now Playing and Equalizer.
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, Heart, ListPlus, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, SlidersHorizontal, Volume2 } from "lucide-react";
import { api, thumbSrc, type ArtPalette, type SignalPath, type TrackFileInfo } from "../lib/api";
import { LyricsView, useLyrics } from "../components/Lyrics";
import { SleepButton } from "../components/SleepButton";
import { EQ_LABELS, EQ_PRESETS, fmtTime, PRESET_BASE } from "../lib/format";
import { BUILTIN_PACKS, matchPack, usePackUi, type AudioPack } from "../lib/packs";
import { applyPack } from "../lib/applyPack";
import { DEFAULT_PEQ, heardSpeed, livePosition, usePlayer } from "../store/player";
import { quality } from "../lib/quality";
import { BAND_COLORS, EqGraph, fmtHz, usesGain } from "../components/EqGraph";
import type { PeqBand, PeqKind } from "../lib/api";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { useShallow } from "zustand/react/shallow";
import { useUi } from "../store/ui";
import { Glow } from "../components/Glow";
import { usePlayhead } from "../components/PlayerBar";
import { SpeedControl } from "../components/SpeedControl";
import { BandMeters, Visualiser, WaveSeek, type VizMode } from "../components/Visual";
import { Artwork, Badge, Empty, PageHeader, Slider, Toggle } from "../components/ui";

/** Time played, written straight to the page. */
function Elapsed({ speed }: { speed: number }) {
  const ref = useRef<HTMLSpanElement>(null);
  const show = (pos: number) => { const x = fmtTime(pos / speed); if (ref.current && ref.current.textContent !== x) ref.current.textContent = x; };
  usePlayhead(show, 15);
  useEffect(() => show(livePosition()));
  return <span ref={ref} />;
}

export function NowPlayingPage() {
  const p = usePlayer(useShallow(({ status, statusAt: _a, listened: _l, lastPos: _p, ...s }) => ({ ...s, state: status.state, duration: status.duration })));
  const { settings, setSetting, go } = useUi();
  const t = p.current;
  const pal = useArtPalette(t?.artwork);
  const lyrics = useLyrics(t?.id);
  // Lyrics first when the song has them (unless you picked the visualiser yourself).
  const view = settings.npPanel === "visualiser" || (settings.npPanel === "auto" && !lyrics?.lines.length) ? "visualiser" : "lyrics";
  if (!t) return <Empty icon={<Play className="h-7 w-7" />} title="Nothing playing" body="Pick a track from your library or SoundCloud." />;
  const playing = p.state === "playing";
  const dur = p.duration ?? t.duration;
  const vars = (pal ? { "--np-a": pal.primary.join(" "), "--np-b": pal.secondary.join(" ") } : {}) as CSSProperties;
  return (
    <div className="relative" style={vars}>
      <div aria-hidden className="pointer-events-none absolute -inset-10 -z-10 overflow-hidden">
        <div className="np-blob" style={{ left: "-12%", top: "-22%", ["--c" as string]: pal ? `rgb(${pal.primary.join(" ")})` : "rgb(var(--accent))" }} />
        <div className="np-blob" style={{ right: "-18%", top: "18%", ["--c" as string]: pal ? `rgb(${pal.secondary.join(" ")})` : "rgb(var(--accent2))" }} />
      </div>
      {settings.ambientArtwork && thumbSrc(t.artwork, 192) && (
        <Glow src={thumbSrc(t.artwork, 96)} className="ambient -z-10" />
      )}
      <div className="grid grid-cols-[minmax(300px,420px)_minmax(0,1fr)] gap-8">
        <div>
          <div className="relative">
            <div className="rounded-[28px] transition-shadow duration-1000" style={{ boxShadow: `0 40px 90px -34px rgb(${pal ? pal.primary.join(" ") : "var(--accent)"} / 0.65), 0 30px 60px -30px rgba(0,0,0,0.9)` }}>
              <Artwork src={t.artwork} title={t.album ?? t.title} size="100%" rounded="rounded-[28px]" className="aspect-square" />
            </div>
            {t.source === "jamendo" && p.info?.sourceUrl && (
              <button onClick={() => openUrl(p.info!.sourceUrl!)} title={p.info?.attribution ?? undefined} className="absolute bottom-3 left-3 flex items-center gap-1.5 rounded-full bg-black/60 px-3 py-1.5 text-[11.5px] font-medium text-accent2 backdrop-blur">
                <ExternalLink className="h-3.5 w-3.5" /> On Jamendo · {p.info?.licence}
              </button>
            )}
            {t.source === "soundcloud" && (
              <button onClick={() => t.scPermalink && openUrl(t.scPermalink)} className="absolute bottom-3 left-3 flex items-center gap-1.5 rounded-full bg-black/60 px-3 py-1.5 text-[11.5px] font-medium text-orange-200 backdrop-blur">
                <ExternalLink className="h-3.5 w-3.5" /> Listen on SoundCloud
              </button>
            )}
          </div>
          <div className="mt-6">
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0">
                <h1 className="font-display text-[28px] font-semibold leading-tight tracking-tight">{t.title}</h1>
                <button className="mt-1 text-[15px] text-white/60 hover:text-white hover:underline" onClick={() => (t.artistId ? go({ name: "library", tab: "tracks", artistId: t.artistId }) : t.scUserUrl && openUrl(t.scUserUrl))}>
                  {t.artist ?? t.scUser ?? "Unknown artist"}
                </button>
                {t.album && <div className="mt-0.5 text-[13px] text-white/65">{t.album}{t.year ? ` · ${t.year}` : ""}</div>}
              </div>
              <button className={`icon-btn h-11 w-11 ${t.favourite ? "text-rose-400" : ""}`} aria-label="Favourite" onClick={() => p.toggleFavourite(t.id)}><Heart className="h-5 w-5" fill={t.favourite ? "currentColor" : "none"} /></button>
            </div>
            <div className="mt-3 flex flex-wrap gap-1.5">
              {t.source === "soundcloud" ? <Badge tone="sc">SoundCloud · {t.scUser}</Badge> : t.source === "jamendo" ? <Badge tone="accent">Jamendo</Badge> : <Badge>Local file</Badge>}
              {p.info?.licence && <Badge tone={p.info.locked ? "neutral" : "accent"}>{p.info.licence}</Badge>}
              {p.info?.preview && <Badge tone="warn">30-second preview</Badge>}
              {quality(t)?.tone === "warn" && <Badge tone="warn" title={quality(t)!.title}>Converted from a low bitrate</Badge>}
              <QualityBadges trackId={t.id} local={t.source === "local"} kbps={t.bitrate} />
              {t.genre && <Badge>{t.genre}</Badge>}
            </div>
          </div>
        </div>

        <div className="min-w-0 space-y-5">
          <div className="glass rounded-3xl p-5">
            <WaveSeek trackId={t.id} height={84} />
            <div className="mt-2 flex justify-between text-[12px] tabular-nums text-white/65"><Elapsed speed={heardSpeed(p)} /><span>{fmtTime(dur / heardSpeed(p))}</span></div>
            <div className="mt-3 flex items-center justify-between">
              <div className="flex items-center gap-1">
                <button className={`icon-btn ${p.shuffle ? "text-accent2" : ""}`} aria-label="Shuffle" onClick={p.toggleShuffle}><Shuffle className="h-4 w-4" /></button>
                <button className={`icon-btn ${p.repeat !== "off" ? "text-accent2" : ""}`} aria-label="Repeat" onClick={p.cycleRepeat}>{p.repeat === "one" ? <Repeat1 className="h-4 w-4" /> : <Repeat className="h-4 w-4" />}</button>
              </div>
              <div className="flex items-center gap-3">
                <button className="icon-btn h-11 w-11" aria-label="Previous" onClick={p.previous}><SkipBack className="h-5 w-5" fill="currentColor" /></button>
                <button className="grid h-14 w-14 place-items-center rounded-full bg-gradient-to-br from-accent to-accent2 shadow-glow transition hover:scale-105 active:scale-95" aria-label={playing ? "Pause" : "Play"} onClick={p.toggle}>
                  {playing ? <Pause className="h-6 w-6" fill="currentColor" /> : <Play className="ml-1 h-6 w-6" fill="currentColor" />}
                </button>
                <button className="icon-btn h-11 w-11" aria-label="Next" onClick={() => p.next()}><SkipForward className="h-5 w-5" fill="currentColor" /></button>
              </div>
              <div className="flex items-center gap-1">
                <button className="icon-btn" aria-label="Add to playlist" onClick={() => useUi.setState({ dialog: { kind: "addToPlaylist", trackIds: [t.id] } })}><ListPlus className="h-4 w-4" /></button>
                <SleepButton />
                <button className="icon-btn" aria-label="Equalizer" onClick={() => go({ name: "equalizer" })}><SlidersHorizontal className="h-4 w-4" /></button>
              </div>
            </div>
            <div className="mt-3 flex items-center gap-3">
              <Volume2 className="h-4 w-4 text-white/65" />
              <Slider label="Volume" min={0} max={1} value={p.params.muted ? 0 : p.params.volume} onChange={(v) => p.setParams({ volume: v, muted: false })} />
              <span className="w-10 text-right text-[12px] tabular-nums text-white/65">{Math.round((p.params.muted ? 0 : p.params.volume) * 100)}%</span>
            </div>
          </div>

          <SpeedControl />

          <div className="glass rounded-3xl p-5">
            <div className="mb-3 flex items-center justify-between">
              <div className="flex gap-1" role="tablist" aria-label="Now Playing panel">
                {(["lyrics", "visualiser"] as const).map((v) => (
                  <button key={v} role="tab" aria-selected={view === v} className={`chip h-7 px-3 text-[12px] capitalize ${view === v ? "chip-on" : ""}`} onClick={() => setSetting("npPanel", v)}>
                    {v}{v === "lyrics" && lyrics?.synced ? <span className="ml-1.5 h-1.5 w-1.5 rounded-full bg-accent2" title="Synced" /> : null}
                  </button>
                ))}
              </div>
              {view === "visualiser" && (
                <div className="flex gap-1">
                  {(["bars", "wave", "radial", "spectrum"] as VizMode[]).map((m) => (
                    <button key={m} className={`chip h-6 px-2.5 text-[11.5px] capitalize ${settings.visualiserMode === m ? "chip-on" : ""}`} onClick={() => setSetting("visualiserMode", m)}>{m}</button>
                  ))}
                </div>
              )}
              {view === "lyrics" && lyrics && <span className="text-[11.5px] text-white/60">{lyrics.synced ? "Synced · click a line to jump" : "Not synced"} · {lyrics.source === "lrc" ? ".lrc file" : "from tags"}</span>}
            </div>
            {view === "lyrics" ? (
              <LyricsView lyrics={lyrics} height={300} />
            ) : (
              <div className="grid grid-cols-[minmax(0,1fr)_200px] items-center gap-6">
                {settings.visualiserEnabled ? <Visualiser mode={settings.visualiserMode} height={170} /> : <div className="grid h-[170px] place-items-center text-[12.5px] text-white/60">Visualiser off (Settings → Appearance)</div>}
                <BandMeters />
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

export function EqualizerPage() {
  const p = usePlayer();
  const params = p.params;
  const locked = !!p.info?.locked;
  const setBand = (i: number, v: number) => {
    const eq = [...params.eq];
    eq[i] = v;
    p.setParams({ eq });
  };
  const activePreset = Object.entries(EQ_PRESETS).find(([, v]) => v.every((x, i) => x === params.eq[i]))?.[0];
  const [sel, setSel] = useState<number | null>(null);
  const setPeq = (i: number, b: Partial<PeqBand>) => {
    const peq = params.peq.map((x, j) => (j === i ? { ...x, ...b } : x));
    p.setParams({ peq, eqEnabled: true });
  };
  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Equalizer" subtitle="Shape the sound in real time. Applied after time-stretching, so it works at any speed.">
        <div className="flex items-center gap-3 rounded-full border border-white/[0.08] bg-white/[0.04] py-1 pl-4 pr-1">
          <span className="text-[13px]">Equalizer</span>
          <Toggle label="Enable equalizer" on={params.eqEnabled} onChange={(v) => p.setParams({ eqEnabled: v })} />
        </div>
      </PageHeader>
      {locked && <div className="mb-4 rounded-2xl bg-white/[0.04] p-3 text-[12.5px] text-white/[0.72]">{p.info?.lockReason} Effects are bypassed for this track.</div>}
      <SoundPresets />
      <div className="glass mb-5 rounded-3xl p-6">
        <div className="mb-4 flex items-center justify-between gap-3">
          <div className="flex gap-1.5" role="tablist" aria-label="Equaliser type">
            <button role="tab" aria-selected={!params.eqParametric} className={`chip ${!params.eqParametric ? "chip-on" : ""}`} onClick={() => p.setParams({ eqParametric: false })}>Graphic · 10 band</button>
            <button role="tab" aria-selected={params.eqParametric} className={`chip ${params.eqParametric ? "chip-on" : ""}`} onClick={() => p.setParams({ eqParametric: true, eqEnabled: true })}>Parametric · 8 band</button>
          </div>
          <span className="text-[11.5px] text-white/65">{params.eqParametric ? "Drag a point to move it · scroll for width (Q) · double-click to flatten" : "Curve includes bass, treble, filters and headroom"}</span>
        </div>
        <EqGraph params={params} onBand={setPeq} selected={sel} onSelect={setSel} />
        {params.eqParametric ? (
          <ParametricBands bands={params.peq} selected={sel} onSelect={setSel} onBand={setPeq} onReset={() => p.setParams({ peq: DEFAULT_PEQ })} dim={!params.eqEnabled} />
        ) : (<>
        <div className="mb-5 mt-5 flex flex-wrap gap-1.5">
          {Object.keys(EQ_PRESETS).map((name) => (
            <button key={name} className={`chip ${activePreset === name ? "chip-on" : ""}`} onClick={() => p.setParams({ eq: EQ_PRESETS[name], eqEnabled: true })}>{name}</button>
          ))}
        </div>
        <div className={`grid grid-cols-10 gap-2 ${params.eqEnabled ? "" : "opacity-40"}`}>
          {params.eq.map((v, i) => (
            <div key={i} className="flex flex-col items-center gap-2">
              <span className={`text-[12px] font-semibold tabular-nums ${v ? "text-accent2" : "text-white/65"}`}>{v > 0 ? "+" : ""}{v.toFixed(1)}</span>
              <div className="relative h-[220px] w-9 rounded-full bg-white/[0.03]">
                <div className="absolute left-1/2 top-1/2 h-px w-5 -translate-x-1/2 bg-white/15" />
                <div className="absolute left-1/2 top-1/2 w-[196px] -translate-x-1/2 -translate-y-1/2 -rotate-90">
                  <Slider label={`${EQ_LABELS[i]} Hz`} min={-12} max={12} step={0.5} value={v} onChange={(x) => setBand(i, x)} />
                </div>
              </div>
              <span className="text-[11.5px] text-white/65">{EQ_LABELS[i]}</span>
            </div>
          ))}
        </div>
        </>)}
      </div>
      <div className="grid grid-cols-2 gap-5">
        <div className="glass space-y-5 rounded-3xl p-6">
          <h2 className="section-title">Tone</h2>
          <Row label="Bass" value={`${params.bassDb > 0 ? "+" : ""}${params.bassDb.toFixed(1)} dB`}><Slider label="Bass" min={-12} max={12} step={0.5} value={params.bassDb} onChange={(v) => p.setParams({ bassDb: v })} /></Row>
          <Row label="Treble" value={`${params.trebleDb > 0 ? "+" : ""}${params.trebleDb.toFixed(1)} dB`}><Slider label="Treble" min={-12} max={12} step={0.5} value={params.trebleDb} onChange={(v) => p.setParams({ trebleDb: v })} /></Row>
          <Row label="Pre-amp gain" value={`${params.gainDb > 0 ? "+" : ""}${params.gainDb.toFixed(1)} dB`}><Slider label="Gain" min={-12} max={12} step={0.5} value={params.gainDb} onChange={(v) => p.setParams({ gainDb: v })} /></Row>
          <Row label="Balance" value={params.balance === 0 ? "Centre" : params.balance < 0 ? `L ${Math.round(-params.balance * 100)}` : `R ${Math.round(params.balance * 100)}`}><Slider label="Balance" min={-1} max={1} step={0.05} value={params.balance} onChange={(v) => p.setParams({ balance: Math.abs(v) < 0.04 ? 0 : v })} /></Row>
        </div>
        <div className="glass space-y-5 rounded-3xl p-6">
          <h2 className="section-title">Space & level</h2>
          <Row label="Reverb" value={`${Math.round(params.reverbMix * 100)}%`}><Slider label="Reverb amount" min={0} max={1} step={0.01} value={params.reverbMix} onChange={(v) => p.setParams({ reverbMix: v })} /></Row>
          <Row label="Room size" value={`${Math.round(params.reverbSize * 100)}%`}><Slider label="Room size" min={0} max={1} step={0.01} value={params.reverbSize} onChange={(v) => p.setParams({ reverbSize: v })} /></Row>
          <div className="flex items-center justify-between">
            <div><div className="text-[13px] font-medium">Original Audio</div><div className="text-[11.5px] text-white/65">Bypass speed, pitch and every effect to compare. Your settings stay as they are.</div></div>
            <Toggle label="Original Audio" on={params.bypass} onChange={(v) => p.setParams({ bypass: v })} />
          </div>
          <div className="flex items-center justify-between">
            <div><div className="text-[13px] font-medium">Volume normalisation</div><div className="text-[11.5px] text-white/65">Matches every track to −14 LUFS (measured loudness)</div></div>
            <Toggle label="Normalisation" on={params.normalize} onChange={(v) => p.setParams({ normalize: v })} />
          </div>
          <div className="flex items-center justify-between">
            <div><div className="text-[13px] font-medium">“Slowed + reverb” preset</div><div className="text-[11.5px] text-white/65">0.80x, pitch follows speed, 35% reverb</div></div>
            <button className="btn" onClick={() => p.setParams({ speed: 0.8, preservePitch: false, reverbMix: 0.35, reverbSize: 0.75 })}>Apply</button>
          </div>
          <button className="btn w-full" onClick={() => p.setParams({ ...PRESET_BASE, speed: params.speed, preservePitch: params.preservePitch, semitones: params.semitones, eq: EQ_PRESETS.Flat, gainDb: 0, balance: 0, normalize: false, bypass: false })}>Reset all effects</button>
        </div>
      </div>
      <div className="glass mt-5 grid grid-cols-2 gap-x-8 gap-y-5 rounded-3xl p-6">
        <h2 className="section-title col-span-2">8D & filters</h2>
        <Row label="8D speed" value={params.autopanRate ? `${params.autopanRate.toFixed(2)} Hz · one circle every ${Math.round(1 / params.autopanRate)} s` : "Off"}><Slider label="8D speed" min={0} max={0.5} step={0.01} value={params.autopanRate} onChange={(v) => p.setParams({ autopanRate: v < 0.02 ? 0 : v })} /></Row>
        <Row label="8D width" value={`${Math.round(params.autopanDepth * 100)}%`}><Slider label="8D width" min={0} max={1} step={0.05} value={params.autopanDepth} onChange={(v) => p.setParams({ autopanDepth: v })} /></Row>
        <Row label="Muffle (low-pass)" value={params.lowpassHz >= 19000 ? "Off" : `${Math.round(params.lowpassHz)} Hz`}><Slider label="Low-pass cutoff" min={0} max={1} step={0.005} value={Math.log(params.lowpassHz / 200) / Math.log(100)} onChange={(v) => p.setParams({ lowpassHz: v > 0.985 ? 20000 : Math.round(200 * Math.pow(100, v)) })} /></Row>
        <Row label="Thin out (high-pass)" value={params.highpassHz <= 25 ? "Off" : `${Math.round(params.highpassHz)} Hz`}><Slider label="High-pass cutoff" min={0} max={1} step={0.005} value={Math.log(params.highpassHz / 20) / Math.log(100)} onChange={(v) => p.setParams({ highpassHz: v < 0.02 ? 20 : Math.round(20 * Math.pow(100, v)) })} /></Row>
      </div>
    </div>
  );
}

function Row({ label, value, children }: { label: string; value: string; children: React.ReactNode }) {
  return (
    <div>
      <div className="mb-1 flex justify-between text-[13px]"><span className="font-medium">{label}</span><span className="tabular-nums text-white/70">{value}</span></div>
      {children}
    </div>
  );
}

/** One-click edit styles (slowed + reverb, nightcore, 8D, …). */
/** Quick Audio Pack chips (favourites first, else popular packs) with a link to Viral Audio. */
export function SoundPresets({ compact = false, onPick }: { compact?: boolean; onPick?: () => void }) {
  const params = usePlayer((s) => s.params);
  const settings = useUi((s) => s.settings);
  const go = useUi((s) => s.go);
  const packs = [...settings.customPacks, ...BUILTIN_PACKS];
  const active = matchPack(params, packs);
  const favs = settings.favouritePacks.map((id) => packs.find((p) => p.id === id)).filter(Boolean) as AudioPack[];
  const popular = ["slowed-reverb", "sped-up", "nightcore", "8d-spatial", "phonk-edit", "deep-bass", "vinyl-tape", "dreamcore"]
    .map((id) => packs.find((p) => p.id === id)!).filter(Boolean);
  const list = (favs.length ? favs : popular).slice(0, compact ? 8 : 12);
  const pick = (p: AudioPack) => { applyPack(p); onPick?.(); };
  return (
    <div className={compact ? "" : "glass mb-5 rounded-3xl p-5"}>
      {!compact && (
        <div className="mb-3 flex items-baseline justify-between">
          <h2 className="section-title">{favs.length ? "Favourite packs" : "Popular packs"}</h2>
          <button className="text-[12px] text-accent2 hover:underline" onClick={() => go({ name: "viral" })}>All {packs.length} Audio Packs →</button>
        </div>
      )}
      <div className="flex flex-wrap gap-1.5">
        <button className={`chip ${compact ? "h-6 px-2.5 text-[11.5px]" : ""} ${!active && !params.bypass && params.speed === 1 && params.reverbMix === 0 ? "chip-on" : ""}`} onClick={() => { usePlayer.getState().setParams({ ...PRESET_BASE }); usePackUi.setState({ packId: null }); onPick?.(); }}>Normal</button>
        {list.map((pr) => <button key={pr.id} title={pr.desc} className={`chip ${compact ? "h-6 px-2.5 text-[11.5px]" : ""} ${active === pr.id ? "chip-on" : ""}`} onClick={() => pick(pr)}>{pr.name}</button>)}
        {compact && <button className="chip h-6 px-2.5 text-[11.5px] text-accent2" onClick={() => { go({ name: "viral" }); onPick?.(); }}>More…</button>}
      </div>
    </div>
  );
}

const PEQ_KINDS: { id: PeqKind; label: string }[] = [
  { id: "peak", label: "Bell" }, { id: "lowShelf", label: "Lo shelf" }, { id: "highShelf", label: "Hi shelf" },
  { id: "lowPass", label: "Low-pass" }, { id: "highPass", label: "High-pass" }, { id: "notch", label: "Notch" },
];

/** Per-band controls for the parametric equaliser. */
function ParametricBands({ bands, selected, onSelect, onBand, onReset, dim }: {
  bands: PeqBand[]; selected: number | null; onSelect: (i: number) => void; onBand: (i: number, b: Partial<PeqBand>) => void; onReset: () => void; dim: boolean;
}) {
  const logF = (f: number) => Math.log(f / 20) / Math.log(1000);
  return (
    <div className={dim ? "opacity-40" : ""}>
      <div className="mt-5 grid grid-cols-4 gap-3 xl:grid-cols-8">
        {bands.map((b, i) => (
          <div
            key={i}
            onClick={() => onSelect(i)}
            className={`space-y-2.5 rounded-2xl border bg-white/[0.03] p-3 transition ${selected === i ? "border-white/25 bg-white/[0.06]" : "border-white/[0.06]"} ${b.enabled ? "" : "opacity-50"}`}
          >
            <div className="flex items-center justify-between">
              <span className="grid h-5 w-5 place-items-center rounded-full text-[11.5px] font-bold" style={{ background: `${BAND_COLORS[i]}cc` }}>{i + 1}</span>
              <Toggle label={`Band ${i + 1} on`} on={b.enabled} onChange={(v) => onBand(i, { enabled: v })} />
            </div>
            <select className="input h-8 w-full text-[12px]" value={b.kind} aria-label={`Band ${i + 1} type`} onChange={(e) => onBand(i, { kind: e.target.value as PeqKind })}>
              {PEQ_KINDS.map((k) => <option key={k.id} value={k.id}>{k.label}</option>)}
            </select>
            <div>
              <div className="flex justify-between text-[11.5px] text-white/65"><span>Freq</span><span className="tabular-nums text-white/80">{fmtHz(b.freq)} Hz</span></div>
              <Slider label={`Band ${i + 1} frequency`} min={0} max={1} step={0.002} value={logF(b.freq)} onChange={(v) => onBand(i, { freq: Math.round(20 * Math.pow(1000, v)) })} />
            </div>
            <div className={usesGain(b) ? "" : "pointer-events-none opacity-30"}>
              <div className="flex justify-between text-[11.5px] text-white/65"><span>Gain</span><span className="tabular-nums text-white/80">{b.gainDb > 0 ? "+" : ""}{b.gainDb.toFixed(1)} dB</span></div>
              <Slider label={`Band ${i + 1} gain`} min={-18} max={18} step={0.5} value={b.gainDb} onChange={(v) => onBand(i, { gainDb: v })} />
            </div>
            <div>
              <div className="flex justify-between text-[11.5px] text-white/65"><span>Q</span><span className="tabular-nums text-white/80">{b.q.toFixed(2)}</span></div>
              <Slider label={`Band ${i + 1} Q`} min={0} max={1} step={0.005} value={Math.log(b.q / 0.1) / Math.log(100)} onChange={(v) => onBand(i, { q: Math.round(0.1 * Math.pow(100, v) * 100) / 100 })} />
            </div>
          </div>
        ))}
      </div>
      <div className="mt-4 flex justify-end">
        <button className="btn" onClick={onReset}>Reset parametric bands</button>
      </div>
    </div>
  );
}

/** Colours of the playing cover (local artwork only), for the backdrop and glows. */
function useArtPalette(path: string | null | undefined): ArtPalette | null {
  const [pal, setPal] = useState<ArtPalette | null>(null);
  useEffect(() => {
    if (!path || /^(https?:|data:)/.test(path)) { setPal(null); return; }
    let alive = true;
    api.artworkPalette(path).then((x) => alive && setPal(x)).catch(() => alive && setPal(null));
    return () => { alive = false; };
  }, [path]);
  return pal;
}

const PATH_BADGE: Record<SignalPath, { label: string; tone: "good" | "accent" | "violet"; title: string }> = {
  bitExact: { label: "Bit-exact", tone: "good", title: "Every sample reaches your output exactly as stored in the file (before volume and EQ)." },
  resampled: { label: "HQ resampling", tone: "accent", title: "Band-limited sinc resampling (rate conversion or turntable-style speed): flat to 20 kHz, artefacts below −100 dB." },
  stretched: { label: "Time-stretched", tone: "violet", title: "The phase vocoder is keeping pitch while changing speed, or shifting pitch. It switches off by itself at 1.00x." },
};

/** File quality (Lossless / Hi-Res) and what the signal path is doing right now. */
function QualityBadges({ trackId, local, kbps }: { trackId: number; local: boolean; kbps: number | null }) {
  const [info, setInfo] = useState<TrackFileInfo | null>(null);
  const [path, setPath] = useState<SignalPath | null>(null);
  useEffect(() => {
    setInfo(null);
    if (local) api.trackInfo(trackId).then(setInfo).catch(() => {});
  }, [trackId, local]);
  useEffect(() => {
    let alive = true;
    const tick = () => api.signalPath().then((x) => alive && setPath(x)).catch(() => {});
    tick();
    const id = window.setInterval(tick, 1500);
    return () => { alive = false; window.clearInterval(id); };
  }, []);
  const hiRes = !!info?.lossless && ((info.sampleRate ?? 0) > 48000 || (info.bitsPerSample ?? 0) > 16);
  const fmt = info ? `${info.bitsPerSample ? `${info.bitsPerSample}-bit · ` : ""}${info.sampleRate ? `${+(info.sampleRate / 1000).toFixed(1)} kHz` : ""}` : "";
  return (
    <>
      {info?.lossless ? (
        <Badge tone="good" title={`${info.codec.toUpperCase()} · ${fmt}`}>{hiRes ? "Hi-Res" : "Lossless"} · {info.codec.toUpperCase()} {fmt && `· ${fmt}`}</Badge>
      ) : info ? (
        <Badge title={info.codecLong}>{info.codec.toUpperCase()}{info.avgKbps ? ` · ${info.avgKbps} kbps` : ""}</Badge>
      ) : kbps ? <Badge>{kbps} kbps</Badge> : null}
      {path && (
        <Badge tone={PATH_BADGE[path].tone} title={PATH_BADGE[path].title}>
          <span className={`h-1.5 w-1.5 rounded-full ${path === "bitExact" ? "bg-emerald-300" : path === "resampled" ? "bg-cyan-300" : "bg-violet-300"}`} />
          {PATH_BADGE[path].label}
        </Badge>
      )}
    </>
  );
}
