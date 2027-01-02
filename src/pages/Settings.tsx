// Settings: audio, appearance, gaming & shortcuts, library, SoundCloud, about.
import { isMac, shortcutLabel } from "../lib/platform";
import { BlendControls } from "../components/BlendPanel";
import { openPath, openUrl } from "@tauri-apps/plugin-opener";
import { disable as autostartOff, enable as autostartOn, isEnabled as autostartIs } from "@tauri-apps/plugin-autostart";
import { Check, Radio, Smartphone, ExternalLink, FolderOpen, Gamepad2, Info, Keyboard, Library, LogOut, Palette, RefreshCw, Speaker, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { api, on, type BackupInfo, type RemoteInfo, type ProviderInfo, type AudioDiagnostics, type AppResources, type TrackFileInfo, type Folder, type ScAccount, type ScStatus, type ShortcutConfig } from "../lib/api";
import { count, fmtAgo, fmtSpeed, SPEED_PRESETS } from "../lib/format";
import { forgetAllSounds } from "../lib/songSound";
import { audioEventLog, usePlayer } from "../store/player";
import { artBackgroundOn, coverAccentOn, orbsOn, toast, useUi, type Settings } from "../store/ui";
import { noteLines, useUpdates } from "../store/updates";
import { Logo } from "../components/Chrome";
import { Artwork, PageHeader, Slider, Toggle } from "../components/ui";
import { pickFolders } from "./Home";
import { ThemeGallery } from "../components/Themes";

const SECTIONS = [
  { id: "audio", label: "Audio", icon: Speaker },
  { id: "appearance", label: "Appearance", icon: Palette },
  { id: "gaming", label: "Gaming & shortcuts", icon: Gamepad2 },
  { id: "library", label: "Library", icon: Library },
  { id: "sources", label: "Sources & Discord", icon: Radio },
  { id: "phone", label: "Phone & Wi-Fi", icon: Smartphone },
  { id: "about", label: "About", icon: Info },
];

function Card({ title, children, desc }: { title: string; desc?: string; children: ReactNode }) {
  return (
    <section className="glass mb-5 rounded-3xl p-6">
      <h2 className="section-title">{title}</h2>
      {desc && <p className="mt-1 text-[12.5px] text-white/65">{desc}</p>}
      <div className="mt-4 divide-y divide-white/[0.06]">{children}</div>
    </section>
  );
}

function Line({ label, desc, children }: { label: string; desc?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 py-3.5">
      <div className="min-w-0"><div className="text-[13.5px] font-medium">{label}</div>{desc && <div className="mt-0.5 text-[12px] text-white/65">{desc}</div>}</div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export function SettingsPage() {
  const route = useUi((s) => s.route);
  const [section, setSection] = useState(route.name === "settings" && route.section ? (route.section === "soundcloud" ? "sources" : route.section) : "audio");
  return (
    <div className="flex h-full min-h-0 gap-6">
      <nav className="w-[200px] shrink-0 space-y-0.5">
        <PageHeader title="Settings" />
        {SECTIONS.map(({ id, label, icon: Icon }) => (
          <button key={id} onClick={() => setSection(id)} className={`flex h-10 w-full items-center gap-3 rounded-xl px-3 text-[13.5px] transition ${section === id ? "bg-white/[0.07] text-white" : "text-white/[0.72] hover:bg-white/[0.04] hover:text-white"}`}>
            <Icon className={`h-4 w-4 ${section === id ? "text-accent2" : ""}`} /> {label}
          </button>
        ))}
      </nav>
      <div className="min-w-0 flex-1 overflow-y-auto pr-2 pt-[76px]">
        {section === "audio" && <AudioSettings />}
        {section === "appearance" && <AppearanceSettings />}
        {section === "gaming" && <GamingSettings />}
        {section === "library" && <><LibrarySettings /><BackupSettings /></>}
        {section === "sources" && <><ModeSettings /><SourcesSettings /><SoundCloudSettings /><TikTokSettings /><DiscordSettings /></>}
        {section === "phone" && <PhoneSettings />}
        {section === "about" && <About />}
      </div>
    </div>
  );
}

function AudioSettings() {
  const [devs, setDevs] = useState<{ devices: string[]; current: string | null }>({ devices: [], current: null });
  const p = usePlayer();
  const { settings, setSetting } = useUi();
  useEffect(() => { api.devices().then(setDevs); }, []);
  return (
    <>
      <Card title="Output" desc={isMac ? "HumbleBountyHunter plays through your Mac's normal sound output, next to your other apps." : "HumbleBountyHunter plays through the normal Windows audio mixer (WASAPI shared mode), so other apps and recorders hear exactly what you hear."}>
        <Line label="Output device" desc={`Currently: ${devs.current ?? "System default"} · ${(p.status.outRate / 1000).toFixed(1)} kHz`}>
          <select className="input w-[300px]" value={devs.current ?? ""} onChange={async (e) => { try { const n = await api.setDevice(e.target.value || null); toast(`Output: ${n}`, "success"); setDevs(await api.devices()); } catch (err) { toast(String(err), "error"); } }} aria-label="Output device">
            <option value="">System default</option>
            {devs.devices.map((d) => <option key={d} value={d}>{d}</option>)}
          </select>
        </Line>
        {ENHANCERS.test(devs.current ?? "") && (
          <p className="py-3 text-[12.5px] leading-relaxed text-amber-200">This output is a sound enhancer, so songs are processed twice: here and there. For the cleanest sound, pick your speakers or headphones directly, or turn one of the two off.</p>
        )}
        <Line label="Refresh devices" desc="Use after plugging in a headset or interface."><button className="btn" onClick={() => api.devices().then(setDevs)}><RefreshCw className="h-4 w-4" /> Refresh</button></Line>
      </Card>
      <Card title="Speed & pitch">
        <Line label="Preserve pitch by default" desc="Time-stretching keeps the key when you change speed."><Toggle label="Preserve pitch" on={p.params.preservePitch} onChange={(v) => p.setParams({ preservePitch: v })} /></Line>
        <Line label="Default speed when HumbleBountyHunter starts" desc="Your current speed is remembered between tracks; this applies at launch.">
          <select className="input w-[140px]" value={settings.defaultSpeed} onChange={(e) => setSetting("defaultSpeed", parseFloat(e.target.value))} aria-label="Default speed">
            {SPEED_PRESETS.map((s) => <option key={s} value={s}>{fmtSpeed(s)}</option>)}
          </select>
        </Line>
        <Line label="Remember each song's sound" desc="Speed, pitch, effects and pack are kept per song. Songs you haven't changed use the sound you chose last.">
          <div className="flex items-center gap-3">
            <button className="btn h-8" onClick={async () => { const n = await api.songSoundsClear(); forgetAllSounds(); toast(n ? `Forgot the sound of ${count(n, "song")}` : "No song has its own sound yet", "info"); }}>Forget all</button>
            <Toggle label="Remember each song's sound" on={settings.rememberSongSound} onChange={(v) => setSetting("rememberSongSound", v)} />
          </div>
        </Line>
        <Line label="Engine" desc="With pitch following speed, HumbleBountyHunter resamples like a turntable (pure varispeed, no artefacts). Preserving pitch or shifting it uses the Signalsmith Stretch phase vocoder, switched in and out seamlessly only while it's needed. At 1.00x your music is not processed at all.">
          <span className="text-[12px] text-white/65">0.50x – 2.00x</span>
        </Line>
      </Card>
      <Card title="From song to song"><div className="max-w-[460px] py-2"><BlendControls /></div></Card>
      <Card title="Quality & level">
        <Line label="Original Audio" desc="Bypass speed, pitch, EQ and effects to compare with the untouched track. Switching is click-free and never saved."><Toggle label="Original Audio" on={p.params.bypass} onChange={(v) => p.setParams({ bypass: v })} /></Line>
        <Line label="Loudness normalisation" desc="Matches every song to −14 LUFS with one fixed gain from the first note (ITU-R BS.1770 measurement, limited to −12 / +6 dB). Songs not measured yet adapt gently while they play."><Toggle label="Normalisation" on={p.params.normalize} onChange={(v) => p.setParams({ normalize: v })} /></Line>
        {p.params.normalize && (
          <Line label="Normalise by" desc={settings.normalizeMode === "album" ? "Whole albums play at one level, keeping quiet intros and loud finales as the artist intended." : "Every song plays at the same level, ideal for shuffled playlists."}>
            <div className="flex gap-1.5" role="radiogroup" aria-label="Normalise by">
              {(["track", "album"] as const).map((m) => (
                <button key={m} role="radio" aria-checked={settings.normalizeMode === m} className={`chip capitalize ${settings.normalizeMode === m ? "chip-on" : ""}`} onClick={() => setSetting("normalizeMode", m)}>{m}</button>
              ))}
            </div>
          </Line>
        )}
        <LoudnessAnalysisLine />
        <Line label="Match source sample rate" desc={`When a new track starts, open the output at the file's own rate if your device supports it, so nothing is resampled. ${isMac ? "This changes the device's rate for every app while it plays." : "Windows shared mode often fixes the rate to the one set in Sound settings; then HumbleBountyHunter's high-quality resampler is used."}`}><Toggle label="Match source sample rate" on={settings.matchSourceRate} onChange={(v) => setSetting("matchSourceRate", v)} /></Line>
        <Line label="Automatic headroom" desc="Lowers the pre-amp by half of your largest EQ or bass boost so boosts stay clean instead of hitting the limiter."><Toggle label="Automatic headroom" on={p.params.autoHeadroom} onChange={(v) => p.setParams({ autoHeadroom: v })} /></Line>
        <Line label="Pre-amp gain" desc={`${p.params.gainDb.toFixed(1)} dB — a −1 dBTP true-peak limiter prevents clipping without distorting.`}><div className="w-[220px]"><Slider label="Pre-amp" min={-12} max={12} step={0.5} value={p.params.gainDb} onChange={(v) => p.setParams({ gainDb: v })} /></div></Line>
        <Line label="Equalizer preferences" desc="Bands, presets, bass, treble and reverb."><button className="btn" onClick={() => useUi.getState().go({ name: "equalizer" })}>Open equalizer</button></Line>
      </Card>
      <DiagnosticsCard />
    </>
  );
}

const PATHS = {
  bitExact: { label: "Bit-exact", desc: "Every sample reaches the output exactly as stored in the file (before volume and any EQ you add).", cls: "bg-emerald-400/15 text-emerald-300", dot: "bg-emerald-300" },
  resampled: { label: "High-quality resampling", desc: "Converted with a 192-tap band-limited sinc filter: flat to 20 kHz, aliasing below −100 dB. Pitch-following speed uses the same clean resampling.", cls: "bg-cyan-400/15 text-cyan-200", dot: "bg-cyan-300" },
  stretched: { label: "Time-stretched", desc: "The phase vocoder is changing speed while keeping pitch, or shifting pitch. It switches off by itself when you return to 1.00x.", cls: "bg-violet-400/15 text-violet-200", dot: "bg-violet-300" },
} as const;

/** Background loudness measurement: on/off and progress. */
function LoudnessAnalysisLine() {
  const { settings, setSetting } = useUi();
  const [prog, setProg] = useState<[number, number] | null>(null);
  const [heard, setHeard] = useState<[number, number] | null>(null);
  useEffect(() => {
    api.diagnostics().then((d) => setProg([d.loudnessDone, d.loudnessTotal])).catch(() => {});
    api.analysis().then(setHeard).catch(() => {});
    const un = on<[number, number]>("loudness-progress", setProg);
    const un2 = on<[number, number]>("analysis-progress", setHeard);
    return () => { un.then((f) => f()); un2.then((f) => f()); };
  }, []);
  const [done, total] = prog ?? [0, 0];
  const pct = total ? Math.round((done / total) * 100) : 0;
  const status = !total ? "No local tracks yet." : done >= total ? `Loudness of all ${total.toLocaleString()} songs measured.` : `${done.toLocaleString()} of ${total.toLocaleString()} songs measured for loudness (${pct}%). Uses at most half of one CPU core; pauses in Gaming and Lite mode.`;
  return (
    <Line label="Listen to new songs in the background" desc={<>{status}{heard && heard[1] > 0 && <> Tempo, key and quality: {heard[0] >= heard[1] ? "all done" : `${heard[0]} of ${heard[1]}`}. Used for picks and quality labels.</>}</>}>
      <div className="flex items-center gap-3">
        {total > 0 && done < total && settings.loudnessAnalysis && (
          <div className="h-1.5 w-24 overflow-hidden rounded-full bg-white/10" aria-hidden><div className="h-full rounded-full bg-gradient-to-r from-accent to-accent2" style={{ width: `${pct}%` }} /></div>
        )}
        <Toggle label="Measure loudness" on={settings.loudnessAnalysis} onChange={(v) => setSetting("loudnessAnalysis", v)} />
      </div>
    </Line>
  );
}

const fmtDb = (v: number, unit: string) => (v <= -119 ? "—" : `${v > 0 ? "+" : ""}${v.toFixed(1)} ${unit}`);

/** Live audio-quality and performance readout. Polls only while the Audio settings are open. */
function DiagnosticsCard() {
  const [d, setD] = useState<AudioDiagnostics | null>(null);
  const [file, setFile] = useState<TrackFileInfo | null>(null);
  const current = usePlayer((s) => s.current);
  useEffect(() => {
    setFile(null);
    if (current) api.trackInfo(current.id).then(setFile).catch(() => {});
  }, [current?.id]);
  useEffect(() => {
    let alive = true;
    const tick = () => api.diagnostics().then((x) => alive && setD(x)).catch(() => {});
    tick();
    const id = window.setInterval(tick, 1000);
    return () => { alive = false; window.clearInterval(id); };
  }, []);
  if (!d) return null;
  const resampling = d.srcRate && d.srcRate !== d.outRate;
  const pathInfo = PATHS[d.bypass && d.path === "bitExact" ? "bitExact" : d.path];
  const fileText = file
    ? [file.codec.toUpperCase(), file.sampleRate ? `${(file.sampleRate / 1000).toFixed(1)} kHz` : null, file.bitsPerSample ? `${file.bitsPerSample}-bit` : null,
       file.channels ? (file.channels === 1 ? "mono" : file.channels === 2 ? "stereo" : `${file.channels} ch`) : null,
       !file.lossless && file.avgKbps ? `~${file.avgKbps} kbps` : null].filter(Boolean).join(" · ")
    : "—";
  const copyReport = () => {
    const report = { app: "HumbleBountyHunter", at: new Date().toISOString(), diagnostics: d, file, track: current ? { id: current.id, source: current.source } : null, events: audioEventLog };
    navigator.clipboard.writeText(JSON.stringify(report, null, 2)).then(() => toast("Diagnostics copied", "info", 2000)).catch(() => toast("Couldn't copy", "error"));
  };
  const load = Math.round(d.peakLoad * 100);
  const healthy = d.underruns === 0 && d.missedCallbacks === 0 && d.peakLoad < 0.7;
  const stat = (label: string, value: string, warn = false) => (
    <div className="rounded-2xl border border-white/[0.06] bg-white/[0.03] px-4 py-3">
      <div className="text-[11.5px] uppercase tracking-wider text-white/65">{label}</div>
      <div className={`mt-1 font-display text-[16px] font-semibold tabular-nums ${warn ? "text-amber-300" : ""}`}>{value}</div>
    </div>
  );
  return (
    <Card title="Audio diagnostics" desc={healthy ? "Playback is clean: no dropouts and plenty of processing headroom." : "Dropouts or high load detected — see below."}>
      <div className="grid grid-cols-3 gap-3 py-2">
        {stat("Output", `${(d.outRate / 1000).toFixed(1)} kHz`)}
        {stat("Source", d.srcRate ? `${(d.srcRate / 1000).toFixed(1)} kHz` : "—")}
        {stat("Resampling", resampling ? `${(d.srcRate / 1000).toFixed(1)} → ${(d.outRate / 1000).toFixed(1)} kHz (sinc)` : d.srcRate ? "None (native rate)" : "—")}
        <div className="col-span-3 rounded-2xl border border-white/[0.06] bg-white/[0.03] px-4 py-3">
          <div className="flex items-center justify-between gap-3">
            <div className="text-[11.5px] uppercase tracking-wider text-white/65">Signal path</div>
            <span className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11.5px] font-semibold ${pathInfo.cls}`}><span className={`h-1.5 w-1.5 rounded-full ${pathInfo.dot}`} />{pathInfo.label}</span>
          </div>
          <div className="mt-1.5 text-[13.5px] font-medium">{fileText}{file?.lossless && <span className="ml-2 rounded-full bg-emerald-400/15 px-2 py-0.5 text-[11.5px] font-semibold text-emerald-300">Lossless</span>}</div>
          <div className="mt-1 text-[11.5px] text-white/65">{pathInfo.desc}</div>
          <div className="mt-1 text-[11.5px] text-white/60">Decode → {d.path === "stretched" ? "resample → time-stretch / pitch" : resampling || d.path === "resampled" ? "sinc resampler" : "untouched"} → {d.bypass ? "no tone or effects (Original Audio)" : "tone / EQ → effects"} → loudness {d.trackLufs != null ? "(measured)" : "(adaptive)"} → true-peak limiter → volume → {d.device ?? "output"}</div>
        </div>
        {stat("Mode", d.bypass ? "Original" : "Processed")}
        {stat("Loudness (momentary)", fmtDb(d.lufsMomentary, "LUFS"))}
        {stat("Loudness (track)", fmtDb(d.lufsProgramme, "LUFS"))}
        {stat(d.trackLufs != null ? `Gain (measured ${d.trackLufs.toFixed(1)} LUFS)` : "Normalisation gain (adaptive)", `${d.normGainDb > 0 ? "+" : ""}${d.normGainDb.toFixed(1)} dB`)}
        {stat("True peak (pre-limiter)", fmtDb(d.truePeakDb, "dBTP"), d.truePeakDb > d.ceilingDbtp)}
        {stat("Limiter reduction", d.limiterGrDb < -0.05 ? `${d.limiterGrDb.toFixed(1)} dB` : "None", d.limiterGrDb < -3)}
        {stat("Ceiling", `${d.ceilingDbtp.toFixed(1)} dBTP`)}
        {stat("Audio thread load (peak)", `${load}%`, d.peakLoad > 0.7)}
        {stat("Dropouts", `${d.underruns + d.missedCallbacks}`, d.underruns + d.missedCallbacks > 0)}
        {stat("Device", d.device ?? "—")}
      </div>
      <div className="flex items-start justify-between gap-4 py-3">
        <div className="min-w-0 flex-1">
          <div className="text-[12px] font-medium text-white/70">Recent audio events</div>
          {audioEventLog.length ? (
            <ul className="mt-1 max-h-28 space-y-0.5 overflow-y-auto text-[11.5px] text-white/65">
              {audioEventLog.slice(0, 8).map((e, i) => <li key={i}><span className="tabular-nums text-white/60">{new Date(e.at).toLocaleTimeString()}</span> {e.text}</li>)}
            </ul>
          ) : <div className="mt-1 text-[11.5px] text-white/60">No device changes or errors this session.</div>}
        </div>
        <button className="btn shrink-0" onClick={copyReport}>Copy report</button>
      </div>
    </Card>
  );
}

/** Songs you favourited on TikTok, from TikTok's own data export. */
function TikTokSettings() {
  const go = useUi((s) => s.go);
  const imported = useUi((s) => s.settings.tiktokImport);
  return (
    <Card title="TikTok">
      <Line label="Favourite sounds" desc={imported ? `${imported.sounds.length} sounds imported. Find them under Library → TikTok.` : "Match the sounds you favourited on TikTok to songs in your library."}>
        <button className="btn" onClick={() => go({ name: "tiktok" })}>{imported ? "Open" : "Import"}</button>
      </Line>
    </Card>
  );
}

/** Programs that process everything Windows plays. */
const ENHANCERS = /fxsound|voicemeeter|boom ?3d|nahimic|equalizer apo|sonic studio|dts|dolby|razer surround|letasoft/i;

/** Connected providers, and the Jamendo client ID. */
function SourcesSettings() {
  const [providers, setProviders] = useState<ProviderInfo[]>([]);
  const [id, setId] = useState("");
  const [busy, setBusy] = useState(false);
  const reload = () => api.providers().then(setProviders).catch(() => {});
  useEffect(() => { reload(); }, []);
  const jam = providers.find((p) => p.id === "jamendo");
  const save = async (value: string | null) => {
    setBusy(true);
    try {
      const on = await api.jamendoSetClientId(value);
      toast(on ? "Jamendo connected" : "Jamendo disconnected", "info", 2500);
      setId("");
      reload();
    } catch (e) {
      toast(String(e), "error", 6000);
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Card title="Music sources" desc="Search, Discover and playback use every connected source. A source is only listed as connected once it works.">
        {providers.map((p) => (
          <Line key={p.id} label={p.name} desc={p.connected ? `Connected · audio changes: ${p.canModifyAudio}` : p.needs === "planned" ? "Planned for a later version" : `Needs ${p.needs}`}>
            <span className={`rounded-full px-2.5 py-1 text-[11.5px] font-semibold ${p.connected ? "bg-emerald-400/15 text-emerald-300" : "bg-white/[0.06] text-white/65"}`}>{p.connected ? "Connected" : "Not connected"}</span>
          </Line>
        ))}
      </Card>
      <Card title="Jamendo" desc="Free, legal independent music under Creative Commons licences, through Jamendo's official API. For non-commercial use. Audio is streamed and buffered only while it plays — never stored for offline use.">
        <Line label="API client ID" desc={<>Create a free app at <button className="text-accent2 hover:underline" onClick={() => openUrl("https://devportal.jamendo.com/")}>devportal.jamendo.com</button> and paste its Client ID. HumbleBountyHunter checks it before saving.</>}>
          <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); if (id.trim()) save(id.trim()); }}>
            <input className="input w-[220px]" placeholder={jam?.connected ? "•••••••• (saved)" : "Client ID"} value={id} onChange={(e) => setId(e.target.value)} aria-label="Jamendo client ID" />
            <button className="btn-primary" disabled={busy || !id.trim()} type="submit">{busy ? "Checking…" : "Save"}</button>
            {jam?.connected && <button className="btn" type="button" disabled={busy} onClick={() => save(null)}>Disconnect</button>}
          </form>
        </Line>
        <Line label="Licences" desc="Every Jamendo track keeps its Creative Commons licence, artist credit and a link to its Jamendo page. No-Derivatives (ND) tracks play exactly as published, without speed, pitch or effects.">
          <span className="text-[12px] text-white/65">Automatic</span>
        </Line>
      </Card>
    </>
  );
}

/** Library backups: automatic before every update and daily; restore any of the last 10. */
function BackupSettings() {
  const [data, setData] = useState<{ folder: string; library: string; backups: BackupInfo[] } | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const reload = () => api.libraryBackups().then(setData).catch(() => {});
  useEffect(() => { reload(); }, []);
  const label = (r: string) => r === "daily" ? "Daily" : r === "manual" ? "Manual" : r === "before-restore" ? "Before a restore" : r.startsWith("before-v") ? "Before update" : r;
  const size = (b: number) => b > 1048576 ? `${(b / 1048576).toFixed(1)} MB` : `${Math.max(1, Math.round(b / 1024))} KB`;
  return (
    <Card title="Library backups" desc="Your library, playlists, favourites, history, packs, profile and settings are kept through every update. HumbleBountyHunter also backs everything up automatically before each update and once a day, and restores the newest backup by itself if the library is ever damaged.">
      <Line label="Back up now" desc={data ? `Saved in ${data.folder}` : ""}>
        <div className="flex gap-2">
          <button className="btn" onClick={() => data && openPath(data.folder).catch(() => {})}>Open folder</button>
          <button className="btn-primary" onClick={async () => { try { await api.libraryBackupNow(); toast("Library backed up", "success"); reload(); } catch (e) { toast(String(e), "error"); } }}>Back up now</button>
        </div>
      </Line>
      {data?.backups.length ? data.backups.map((b) => (
        <Line key={b.name} label={new Date(b.created * 1000).toLocaleString()} desc={`${label(b.reason)} · ${size(b.bytes)}`}>
          {confirm === b.name ? (
            <div className="flex items-center gap-2">
              <span className="text-[12px] text-amber-200">HumbleBountyHunter restarts and your current library is backed up first.</span>
              <button className="btn" onClick={() => setConfirm(null)}>Cancel</button>
              <button className="btn-primary" onClick={() => api.libraryRestore(b.name).catch((e) => toast(String(e), "error"))}>Restore</button>
            </div>
          ) : <button className="btn" onClick={() => setConfirm(b.name)}>Restore…</button>}
        </Line>
      )) : <div className="py-3 text-[12.5px] text-white/65">No backups yet — the first one is made automatically today.</div>}
    </Card>
  );
}

/** Phone remote and Wi-Fi file sharing (local network only). */
function PhoneSettings() {
  const [info, setInfo] = useState<RemoteInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const reload = () => api.remoteInfo().then(setInfo).catch(() => {});
  useEffect(() => {
    reload();
    const u = on("remote-paired", reload);
    return () => { u.then((f) => f()); };
  }, []);
  const set = async (v: boolean) => {
    setBusy(true);
    try { setInfo(await api.remoteSet(v)); } catch (e) { toast(String(e), "error", 7000); } finally { setBusy(false); }
  };
  const on_ = !!info?.running;
  return (
    <>
      <Card title="Phone & Wi-Fi" desc="Use your phone as a remote and send songs between your phone and PC over your home Wi-Fi. Everything stays on your network — no internet or account.">
        <Line label="Phone remote & file sharing" desc={on_ ? `Running at ${info?.url}` : `Off. When you turn it on, ${isMac ? "your Mac may ask whether HumbleBountyHunter may find devices on your network" : "Windows may ask to allow HumbleBountyHunter on private networks"}. Choose Allow.`}>
          <Toggle label="Phone remote" on={on_} onChange={(v) => !busy && set(v)} />
        </Line>
      </Card>
      {on_ && info && (
        <Card title="Connect your phone" desc="Phone and PC must be on the same Wi-Fi.">
          <div className="grid gap-6 py-3 md:grid-cols-[240px_1fr]">
            <div className="rounded-2xl bg-white p-2.5 [&_svg]:h-auto [&_svg]:w-full" aria-label="QR code to connect your phone" dangerouslySetInnerHTML={{ __html: info.qrSvg ?? "" }} />
            <div className="space-y-4">
              <div><div className="label">1 · Scan the QR code</div><div className="text-[13px] text-white/60">Open your phone camera and tap the link. It connects instantly.</div></div>
              <div><div className="label">…or open this address on your phone</div><div className="mt-1 font-mono text-[15px] text-accent2">{info.url}</div><div className="text-[12.5px] text-white/70">and enter the PIN</div>
                <div className="mt-1 font-display text-[30px] font-semibold tracking-[0.35em] grad-text">{info.pin}</div></div>
              <div className="text-[12.5px] text-white/70">Tip: on the phone, use “Add to Home Screen” to get HumbleBountyHunter Remote as an app.</div>
            </div>
          </div>
          <Line label="Connected phones" desc={info.devices ? `${info.devices} device${info.devices > 1 ? "s" : ""} paired. Forgetting them makes every phone pair again.` : "None yet."}>
            <button className="btn" disabled={!info.devices || busy} onClick={async () => { setInfo(await api.remoteForget()); toast("All phones disconnected"); }}>Forget all</button>
          </Line>
          <Line label="Songs from your phone go to" desc="This folder is part of your library, so sent songs show up automatically.">
            <span className="max-w-[320px] truncate text-[12px] text-white/70" title={info.inbox ?? ""}>{info.inbox}</span>
          </Line>
          <Line label="What phones can do" desc="Play, pause, skip, seek, speed, volume, Original A/B, Audio Packs, favourite, search and play your library, send songs to the PC, and save your own local songs to the phone. Jamendo and SoundCloud streams are never shared.">
            <span />
          </Line>
        </Card>
      )}
    </>
  );
}

/** Discord Rich Presence ("Listening to HumbleBountyHunter"). */
function DiscordSettings() {
  const { settings: s } = useUi();
  const [id, setId] = useState(s.discordAppId);
  const [on, setOn] = useState(s.discordEnabled);
  const apply = async (enabled: boolean, appId: string) => {
    try {
      await api.discordConfigure(enabled, appId || null);
      useUi.setState((st) => ({ settings: { ...st.settings, discordEnabled: enabled, discordAppId: appId } }));
      setOn(enabled);
      toast(enabled ? "Discord status on — it appears while Discord is open" : "Discord status off", "info", 2500);
    } catch (e) {
      toast(String(e), "error", 6000);
    }
  };
  return (
    <Card title="Discord" desc="Show what you're listening to on your Discord profile: song, artist, your Audio Pack and speed, with a live progress bar. Uses the Discord app on this PC; nothing else is shared.">
      <Line label="Show on Discord" desc={id ? "Updates within a few seconds; clears when you pause." : "Add an application ID first."}>
        <Toggle label="Discord Rich Presence" on={on} onChange={(v) => id ? apply(v, id) : toast("Add your Discord application ID first", "error")} />
      </Line>
      <Line label="Discord application ID" desc={<>At <button className="text-accent2 hover:underline" onClick={() => openUrl("https://discord.com/developers/applications")}>discord.com/developers</button> create an app named HumbleBountyHunter (that name shows as “Listening to HumbleBountyHunter”), copy its Application ID. Optional: under Rich Presence → Art Assets upload an image named <code>sonora</code>.</>}>
        <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); apply(true, id.trim()); }}>
          <input className="input w-[200px]" inputMode="numeric" placeholder="e.g. 1234567890123456789" value={id} onChange={(e) => setId(e.target.value.replace(/[^0-9]/g, ""))} aria-label="Discord application ID" />
          <button className="btn-primary" type="submit" disabled={!id.trim()}>Save</button>
        </form>
      </Line>
    </Card>
  );
}

/** The choice from the first start. */
function ModeSettings() {
  const { settings: s, setSetting } = useUi();
  return (
    <Card title="How you listen">
      <Line label="Main source" desc={s.appMode === "spotify" ? "Your Spotify Premium account. Your own files stay available." : "Your own files, with every sound feature. Choose Spotify to add it to the sidebar."}>
        <div className="flex gap-1.5">{([["files", "My own music"], ["spotify", "My Spotify"]] as const).map(([id, l]) => <button key={id} className={`chip ${s.appMode === id ? "chip-on" : ""}`} onClick={() => setSetting("appMode", id)}>{l}</button>)}</div>
      </Line>
    </Card>
  );
}

function AppearanceSettings() {
  const { settings: s, setSetting } = useUi();
  const accents = [
    ["violet", "#8b5cf6", "#38bdf8"], ["blue", "#3b82f6", "#22d3ee"], ["teal", "#14b8a6", "#7dd3fc"], ["rose", "#ec4899", "#a78bfa"],
    ["amber", "#f59e0b", "#f472b6"], ["emerald", "#10b981", "#a3e635"], ["sunset", "#f97316", "#ec4899"], ["ice", "#7dd3fc", "#c4b5fd"],
    ["crimson", "#e11d48", "#fb923c"], ["mono", "#94a3b8", "#e2e8f0"],
  ];
  const themes: [Settings["theme"], string, string][] = [["dark", "Dark", "#0b0c12"], ["midnight", "Midnight (OLED)", "#000"], ["slate", "Slate", "#111827"], ["deep-ocean", "Deep ocean", "#06131f"], ["plum", "Plum", "#140a1c"]];
  const custom = !!s.customAccent;
  /** Is this setting in force, or does the theme decide it? */
  const mine = (k: string) => !s.themeName || s.themeTweaks.includes(k);
  const shownAccent = custom || coverAccentOn(s) || !mine("accent") ? null : s.accent;
  return (
    <>
    <ThemeGallery>
      <div className="flex items-center gap-3 pb-1 pt-1">
        <h3 className="mr-auto text-[14px] font-semibold">Make it yours</h3>
        {s.themeName && s.themeTweaks.length > 0 && <button className="btn h-8" onClick={() => setSetting("themeName", s.themeName)}>Back to the theme as it was</button>}
      </div>
      <p className="text-[12.5px] text-white/65">{s.themeName ? "These go on top of the theme you picked." : "Or start from a theme above."}</p>
      <div className="mt-1 divide-y divide-white/[0.06]">
      <Line label="Background tone" desc="Midnight uses true black for OLED screens.">
        <div className="flex flex-wrap justify-end gap-1.5">{themes.map(([id, label, c]) => <button key={id} className={`chip gap-1.5 ${mine("theme") && s.theme === id ? "chip-on" : ""}`} onClick={() => setSetting("theme", id)}><span className="h-3 w-3 rounded-full border border-white/20" style={{ background: c }} />{label}</button>)}</div>
      </Line>
      <Line label="Accent colour" desc="Gradients, highlights and the visualiser.">
        <div className="flex flex-wrap justify-end gap-2">
          {accents.map(([id, a, b]) => (
            <button key={id} aria-label={id} title={id} onClick={() => { setSetting("accent", id); setSetting("customAccent", null); setSetting("customAccent2", null); setSetting("coverAccent", false); }} className={`grid h-8 w-8 place-items-center rounded-full ring-offset-2 ring-offset-ink-900 transition ${shownAccent === id ? "ring-2 ring-white" : ""}`} style={{ background: `linear-gradient(135deg, ${a}, ${b})` }}>
              {shownAccent === id && <Check className="h-4 w-4" />}
            </button>
          ))}
        </div>
      </Line>
      <Line label="Custom colours" desc="Pick your own two gradient colours.">
        <div className="flex items-center gap-2">
          <input type="color" aria-label="Accent colour 1" className="h-8 w-10 cursor-pointer rounded-lg border border-white/10 bg-transparent" value={s.customAccent ?? "#8b5cf6"} onChange={(e) => { setSetting("customAccent", e.target.value); setSetting("coverAccent", false); }} />
          <input type="color" aria-label="Accent colour 2" className="h-8 w-10 cursor-pointer rounded-lg border border-white/10 bg-transparent" value={s.customAccent2 ?? "#38bdf8"} onChange={(e) => { setSetting("customAccent2", e.target.value); setSetting("coverAccent", false); }} />
          {custom && <button className="btn h-8" onClick={() => { setSetting("customAccent", null); setSetting("customAccent2", null); }}>Use preset</button>}
        </div>
      </Line>
      <Line label="Background" desc="Behind every page.">
        <div className="flex gap-1.5">{(["orbs", "aurora", "mesh", "solid", "artwork"] as const).map((b) => <button key={b} className={`chip capitalize ${mine("background") && s.background === b ? "chip-on" : ""}`} onClick={() => setSetting("background", b)}>{b === "artwork" ? "Album art" : b}</button>)}</div>
      </Line>
      {(artBackgroundOn(s) || orbsOn(s)) && <Line label="Colours from the cover" desc="Buttons and highlights take the colours of the playing album."><Toggle label="Colours from the cover" on={s.coverAccent} onChange={(v) => setSetting("coverAccent", v)} /></Line>}
      </div>
    </ThemeGallery>
    <Card title="Glass & layout">
      <Line label="Glass blur" desc={`${s.glassBlur}px — lower is lighter on older GPUs.`}><div className="w-[200px]"><Slider label="Glass blur" min={0} max={40} step={1} value={s.glassBlur} onChange={(v) => setSetting("glassBlur", Math.round(v))} /></div></Line>
      <Line label="Panel transparency" desc={s.panelOpacity < 0.6 ? "Very see-through" : s.panelOpacity > 1.4 ? "Solid panels" : "Balanced"}><div className="w-[200px]"><Slider label="Panel opacity" min={0.3} max={2} step={0.05} value={s.panelOpacity} onChange={(v) => setSetting("panelOpacity", v)} /></div></Line>
      <Line label="Corners">
        <div className="flex gap-1.5">{(["round", "soft", "sharp"] as const).map((c) => <button key={c} className={`chip capitalize ${s.corners === c ? "chip-on" : ""}`} onClick={() => setSetting("corners", c)}>{c}</button>)}</div>
      </Line>
      <Line label="Interface size" desc={`${Math.round(s.fontScale * 100)}% — text, buttons and spacing together.`}>
        <div className="flex gap-1.5">{[0.9, 1, 1.1, 1.25].map((z) => <button key={z} className={`chip ${s.fontScale === z ? "chip-on" : ""}`} onClick={() => setSetting("fontScale", z)}>{Math.round(z * 100)}%</button>)}</div>
      </Line>
      <Line label="Compact mode" desc="Denser track lists."><Toggle label="Compact" on={s.compact} onChange={(v) => setSetting("compact", v)} /></Line>
      <Line label="Ambient artwork glow" desc="Blurred album art behind Now Playing."><Toggle label="Ambient artwork" on={s.ambientArtwork} onChange={(v) => setSetting("ambientArtwork", v)} /></Line>
    </Card>
    <PerformanceSettings />
    </>
  );
}

/** Live memory and CPU of the app (Rust side) and its interface (WebView2), while visible. */
function MemoryReadout() {
  const [r, setR] = useState<AppResources | null>(null);
  useEffect(() => {
    let alive = true;
    const tick = () => api.resources().then((x) => alive && setR(x)).catch(() => {});
    tick();
    const id = window.setInterval(tick, 2000);
    return () => { alive = false; window.clearInterval(id); };
  }, []);
  if (!r) return null;
  const cell = (label: string, value: string, hint: string) => (
    <div className="rounded-2xl border border-white/[0.06] bg-white/[0.03] px-4 py-3">
      <div className="text-[11.5px] uppercase tracking-wider text-white/65">{label}</div>
      <div className="mt-1 font-display text-[16px] font-semibold tabular-nums">{value}</div>
      <div className="mt-0.5 text-[11.5px] text-white/60">{hint}</div>
    </div>
  );
  return (
    <div className="grid grid-cols-3 gap-3 py-3" aria-live="polite">
      {cell("App & audio engine", `${r.appMb.toFixed(0)} MB`, "Rust: playback, library, tray")}
      {!isMac && cell("Interface", `${r.interfaceMb.toFixed(0)} MB`, `${r.interfaceProcesses} WebView2 process${r.interfaceProcesses === 1 ? "" : "es"}`)}
      {cell("CPU", `${r.cpuPercent.toFixed(1)}%`, "of your whole processor")}
    </div>
  );
}

/** Optimisation switches for slower PCs. */
function PerformanceSettings() {
  const { settings: s, setSetting } = useUi();
  const lite = s.liteMode;
  return (
    <Card title="Performance" desc="Turn things off to make HumbleBountyHunter lighter on older or low-end computers. Audio quality is never reduced.">
      <Line label="Lite mode" desc="One switch for the lightest interface: no blur, shadows, ambient art or animations, solid background, visualiser capped at 30 fps.">
        <Toggle label="Lite mode" on={lite} onChange={(v) => setSetting("liteMode", v)} />
      </Line>
      <Line label="Interface animations" desc={lite ? "Off in Lite mode." : "Also turned off automatically in Gaming Mode."}><Toggle label="Animations" on={s.animations && !lite} onChange={(v) => setSetting("animations", v)} /></Line>
      <Line label="Visualiser" desc="Audio analysis only runs while a visualiser is on screen."><Toggle label="Visualiser" on={s.visualiserEnabled} onChange={(v) => setSetting("visualiserEnabled", v)} /></Line>
      <Line label="Visualiser frame rate" desc={lite ? "Capped at 30 fps in Lite mode." : "Lower uses less CPU."}>
        <div className="flex gap-1.5">{[24, 30, 60, 120].map((f) => <button key={f} className={`chip ${s.visualiserFps === f ? "chip-on" : ""}`} onClick={() => setSetting("visualiserFps", f)}>{f}</button>)}</div>
      </Line>
            <Line label="Unload the interface in the tray" desc={s.closeToTray ? "Tray-only playback: when you close the window, the interface is unloaded to free most of the app's memory. Music keeps playing through your queue, and the tray, media keys, shortcuts and mini player keep working. Opening it again takes a moment." : "Needs “Close button minimises to tray” (Gaming & shortcuts) to be on."}>
        <Toggle label="Unload the interface in the tray" on={s.trayUnload && s.closeToTray} onChange={(v) => setSetting("trayUnload", v)} />
      </Line>
      <MemoryReadout />
    </Card>
  );
}

const ACTION_LABELS: Record<string, string> = {
  playPause: "Play / pause", next: "Next track", previous: "Previous track", volumeUp: "Volume up", volumeDown: "Volume down",
  mute: "Mute", speedUp: "Speed up", slowDown: "Slow down", resetSpeed: "Normal speed (1.00x)", gamingMode: "Toggle Gaming Mode",
};

function keyToAccel(e: React.KeyboardEvent): string | null {
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean) as string[];
  const code = e.code;
  if (["ControlLeft", "ControlRight", "AltLeft", "AltRight", "ShiftLeft", "ShiftRight", "MetaLeft", "MetaRight"].includes(code)) return null;
  if (!mods.length && !/^F\d+$|^Media/.test(code)) return null;
  const key = code.startsWith("Key") ? code.slice(3) : code.replace("Arrow", "");
  return [...mods, key].join("+");
}

function GamingSettings() {
  const { settings: s, setSetting, gaming, setGaming } = useUi();
  const [cfg, setCfg] = useState<ShortcutConfig | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [capturing, setCapturing] = useState<string | null>(null);
  const [auto, setAuto] = useState(false);
  useEffect(() => { api.shortcuts().then((c) => { setCfg(c); setErrors(c.errors ?? {}); }); autostartIs().then(setAuto).catch(() => {}); }, []);
  const apply = async (c: ShortcutConfig) => { setCfg(c); const e = await api.applyShortcuts(c.enabled, c.bindings); setErrors(e); if (!Object.keys(e).length) toast("Shortcuts saved", "success", 1800); };
  return (
    <>
      <Card title="Gaming Mode" desc="Keeps music running smoothly behind your game: the window goes to the tray, the visualiser and animations stop to save CPU, and global shortcuts stay active.">
        <Line label="Gaming Mode" desc="Also toggled with its shortcut or from the tray icon."><Toggle label="Gaming Mode" on={gaming} onChange={setGaming} /></Line>
        <Line label="Hide window when Gaming Mode starts"><Toggle label="Hide window" on={s.gamingHideWindow} onChange={(v) => setSetting("gamingHideWindow", v)} /></Line>
        <Line label="Open the mini player in Gaming Mode" desc="Handy on a second monitor."><Toggle label="Mini player" on={s.gamingMiniPlayer} onChange={(v) => setSetting("gamingMiniPlayer", v)} /></Line>
        <Line label="Mini player over games" desc="Works over windowed and borderless games. Games in exclusive fullscreen cover every other window. Hold Ctrl and scroll on the mini player for the same setting."><div className="w-[220px]"><Slider label="How solid the mini player is" min={0.3} max={1} step={0.05} value={s.miniOpacity} onChange={(v) => setSetting("miniOpacity", v)} /></div></Line>
        <Line label="Mini player stays on top"><Toggle label="Always on top" on={s.miniOnTop} onChange={(v) => setSetting("miniOnTop", v)} /></Line>
      </Card>
      <Card title="Background & startup">
        <Line label="Close button minimises to tray" desc="Music keeps playing; quit from the tray menu."><Toggle label="Close to tray" on={s.closeToTray} onChange={(v) => setSetting("closeToTray", v)} /></Line>
        <Line label="Start minimised to tray"><Toggle label="Start minimised" on={s.startMinimized} onChange={(v) => setSetting("startMinimized", v)} /></Line>
        <Line label={isMac ? "Open when you log in" : "Launch when Windows starts"}><Toggle label="Launch at startup" on={auto} onChange={async (v) => { try { v ? await autostartOn() : await autostartOff(); setAuto(v); } catch (e) { toast(String(e), "error"); } }} /></Line>
      </Card>
      {cfg && (
        <Card title="Global shortcuts" desc="Work everywhere, even while a game has focus. Click a shortcut, then press the new key combination (with Ctrl, Alt or Shift).">
          <Line label="Enable global shortcuts"><Toggle label="Global shortcuts" on={cfg.enabled} onChange={(v) => apply({ ...cfg, enabled: v })} /></Line>
          {Object.keys(ACTION_LABELS).map((a) => (
            <Line key={a} label={ACTION_LABELS[a]} desc={errors[a] && <span className="text-rose-300">{errors[a]}</span>}>
              <div className="flex items-center gap-2">
                <button
                  className={`flex h-9 min-w-[200px] items-center justify-center gap-2 rounded-xl border px-3 font-mono text-[12.5px] ${capturing === a ? "border-accent bg-accent/15 text-white" : "border-white/[0.08] bg-white/[0.05] text-white/80"}`}
                  onClick={() => setCapturing(a)}
                  onKeyDown={(e) => {
                    if (capturing !== a) return;
                    e.preventDefault();
                    if (e.key === "Escape") return setCapturing(null);
                    if (e.key === "Backspace") { setCapturing(null); return apply({ ...cfg, bindings: { ...cfg.bindings, [a]: "" } }); }
                    const acc = keyToAccel(e);
                    if (acc) { setCapturing(null); apply({ ...cfg, bindings: { ...cfg.bindings, [a]: acc } }); }
                  }}
                  onBlur={() => setCapturing(null)}
                >
                  <Keyboard className="h-3.5 w-3.5 text-white/65" />
                  {capturing === a ? "Press keys…" : (cfg.bindings[a] && shortcutLabel(cfg.bindings[a])) || "Not set"}
                </button>
                <button className="chip" onClick={() => apply({ ...cfg, bindings: { ...cfg.bindings, [a]: cfg.defaults[a] } })}>Default</button>
              </div>
            </Line>
          ))}
        </Card>
      )}
      {!isMac && <Card title="NVIDIA ShadowPlay / Instant Replay" desc="HumbleBountyHunter's processed audio (speed, pitch, EQ) is mixed by Windows like any other app, so recorders capture what you hear.">
        <div className="space-y-2 py-3 text-[12.5px] leading-relaxed text-white/60">
          <p>1. Open the NVIDIA app (or GeForce Experience) → Settings → Capture → Audio.</p>
          <p>2. Use <b className="text-white/80">System sounds</b> capture (or “Separate both tracks” and include system audio). HumbleBountyHunter plays on your default output unless you picked another device above — record that device.</p>
          <p>3. If music is missing from clips: make sure HumbleBountyHunter and the game output to the same device, and that Windows Sound settings haven't muted HumbleBountyHunter in the volume mixer.</p>
          <p className="text-white/65">HumbleBountyHunter never hooks into or changes recorders — it only plays normal audio.</p>
        </div>
      </Card>}
    </>
  );
}

function LibrarySettings() {
  const [folders, setFolders] = useState<Folder[]>([]);
  const { settings: s, setSetting, libraryVersion } = useUi();
  useEffect(() => { api.folders().then(setFolders); }, [libraryVersion]);
  return (
    <>
      <Card title="Music folders" desc="Scanned recursively. Only changed files are re-read on rescans.">
        <Line label="Watch folders for changes" desc="Songs you add to, rename in or delete from these folders appear or disappear in HumbleBountyHunter automatically — no rescan needed. Renamed files keep their playlists and history.">
          <Toggle label="Watch folders" on={s.watchFolders} onChange={(v) => setSetting("watchFolders", v)} />
        </Line>
        {folders.map((f) => (
          <Line key={f.id} label={f.path} desc={`${count(f.trackCount, "song")} · scanned ${fmtAgo(f.lastScan)}`}>
            <button className="btn hover:!bg-rose-500/20" onClick={async () => { await api.removeFolder(f.id, true); useUi.getState().bumpLibrary(); toast("Folder removed from library (files untouched)"); }}><Trash2 className="h-4 w-4" /> Remove</button>
          </Line>
        ))}
        <div className="flex gap-2 pt-4">
          <button className="btn-primary" onClick={pickFolders}><FolderOpen className="h-4 w-4" /> Add folder</button>
          <button className="btn" onClick={() => api.rescan(false)}><RefreshCw className="h-4 w-4" /> Rescan changes</button>
          <button className="btn" onClick={() => api.rescan(true)}>Full rescan</button>
        </div>
      </Card>
      <Card title="Maintenance">
        <Line label="Scan folders when HumbleBountyHunter starts"><Toggle label="Auto scan" on={s.autoScan} onChange={(v) => setSetting("autoScan", v)} /></Line>
        <Line label="Write edited tags into files by default" desc="Otherwise edits change only HumbleBountyHunter's database."><Toggle label="Write tags" on={s.writeTagsToFiles} onChange={(v) => setSetting("writeTagsToFiles", v)} /></Line>
        <Line label="Copies and messy names" desc="Merge songs you have twice, and fix names, genres and covers.">
          <button className="btn" onClick={() => useUi.getState().go({ name: "tidy" })}>Tidy up</button>
        </Line>
        <Line label="Missing files" desc="Remove entries for files that were deleted or moved.">
          <button className="btn" onClick={async () => { const n = await api.missing(true); useUi.getState().bumpLibrary(); toast(n ? `Removed ${n} missing entries` : "No missing files", "success"); }}>Clean up</button>
        </Line>
      </Card>
    </>
  );
}

function SoundCloudSettings() {
  const [st, setSt] = useState<ScStatus | null>(null);
  const [acc, setAcc] = useState<ScAccount | null>(null);
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.scStatus().then(setSt); api.scAccount().then(setAcc); }, []);
  return (
    <>
      <Card title="SoundCloud" desc={`SoundCloud requires every client to use its own registered app. Credentials are stored in ${isMac ? "your Mac's Keychain" : "Windows Credential Manager"} and only used by HumbleBountyHunter's Rust backend — never in the interface or database.`}>
        <div className="space-y-3 py-3">
          <ol className="list-decimal space-y-1 pl-5 text-[12.5px] text-white/[0.72]">
            <li>Register an app at <button className="text-accent2 hover:underline" onClick={() => openUrl("https://soundcloud.com/you/apps")}>soundcloud.com/you/apps <ExternalLink className="inline h-3 w-3" /></button>.</li>
            <li>Set its redirect URI to <code className="rounded bg-white/[0.07] px-1.5 py-0.5 text-white/80">{st?.redirectUri ?? "http://127.0.0.1:8746/callback"}</code></li>
            <li>Paste the client ID and secret below.</li>
          </ol>
          <div className="grid grid-cols-2 gap-3">
            <label><span className="label">Client ID {st?.clientIdHint && <span className="text-white/60">(saved: {st.clientIdHint})</span>}</span><input className="input mt-1" value={id} onChange={(e) => setId(e.target.value)} placeholder="Client ID" autoComplete="off" /></label>
            <label><span className="label">Client secret</span><input className="input mt-1" type="password" value={secret} onChange={(e) => setSecret(e.target.value)} placeholder="Client secret" autoComplete="off" /></label>
          </div>
          <div className="flex gap-2">
            <button className="btn-primary" disabled={!id || !secret} onClick={async () => { setSt(await api.scSetCredentials(id, secret)); useUi.setState({ soundcloud: true }); setId(""); setSecret(""); toast("Credentials saved", "success"); }}>Save credentials</button>
            {st?.hasCredentials && <button className="btn" onClick={async () => { await api.scDisconnect(); setSt(await api.scSetCredentials(null, null)); useUi.setState({ soundcloud: false }); setAcc(null); toast("Credentials removed"); }}>Remove</button>}
          </div>
        </div>
      </Card>
      <Card title="SoundCloud account" desc="Optional. Public search and playback work without signing in; signing in uses OAuth 2.1 with PKCE in your browser.">
        {acc ? (
          <Line label={acc.username} desc={`Connected ${fmtAgo(acc.connectedAt)}`}>
            <div className="flex items-center gap-3">
              <Artwork src={acc.avatarUrl} title={acc.username} size={36} rounded="rounded-full" />
              <button className="btn" onClick={async () => { await api.scDisconnect(); setAcc(null); setSt(await api.scStatus()); toast("Disconnected from SoundCloud"); }}><LogOut className="h-4 w-4" /> Disconnect</button>
            </div>
          </Line>
        ) : (
          <Line label="Not connected" desc={st?.hasCredentials ? "A browser window opens for you to approve access." : "Save app credentials first."}>
            <button className="btn-primary" disabled={!st?.hasCredentials || busy} onClick={async () => { setBusy(true); try { setAcc(await api.scConnect()); setSt(await api.scStatus()); toast("Connected to SoundCloud", "success"); } catch (e) { toast(String(e), "error", 7000); } finally { setBusy(false); } }}>
              {busy ? "Waiting for browser…" : "Connect SoundCloud"}
            </button>
          </Line>
        )}
      </Card>
      <Card title="SoundCloud playback rules">
        <div className="space-y-2 py-3 text-[12.5px] leading-relaxed text-white/60">
          <p><b className="text-white/80">Speed/pitch/effects</b> apply only to tracks whose Creative Commons licence allows adaptations (CC BY, BY-SA, BY-NC, BY-NC-SA, CC0). Other tracks play unmodified at 1.00x — SoundCloud's API Terms don't allow altering uploads without the creator's consent.</p>
          <p><b className="text-white/80">Previews</b> (30 s) and <b className="text-white/80">blocked / region-restricted</b> tracks are labelled in results and never bypassed.</p>
          <p>Every SoundCloud track shows its uploader and links back to SoundCloud.</p>
        </div>
      </Card>
    </>
  );
}

/** Signed in-app updates from GitHub Releases. */
function UpdateLines() {
  const { status, version, notes, progress, error, note, checkedAt, check, install } = useUpdates();
  const auto = useUi((s) => s.settings.autoUpdate);
  const setSetting = useUi((s) => s.setSetting);
  const busy = status === "checking" || status === "downloading" || status === "installing";
  const state =
    status === "checking" ? "Checking…" :
    status === "none" ? note ?? "You have the latest version." :
    status === "available" ? `Version ${version} is ready to install.` :
    status === "downloading" ? `Downloading ${version}${progress !== undefined ? ` · ${Math.round(progress * 100)}%` : "…"}` :
    status === "installing" ? "Installing — HumbleBountyHunter will restart." :
    status === "error" ? `Couldn't check for updates: ${error}` :
    checkedAt ? "" : "Updates are signed, so only genuine releases install.";
  return (
    <>
      <Line label="Updates" desc={<span className={status === "error" ? "text-rose-300/80" : ""}>{state}</span>}>
        {status === "available" ? (
          <button className="btn btn-primary" onClick={() => install()}>Install and restart</button>
        ) : (
          <button className="btn" disabled={busy} onClick={() => check()}>{status === "checking" ? "Checking…" : "Check for updates"}</button>
        )}
      </Line>
      {(status === "downloading" || status === "installing") && (
        <div className="py-3" role="progressbar" aria-label="Update download" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round((progress ?? 0) * 100)}>
          <div className="h-1.5 overflow-hidden rounded-full bg-white/[0.06]">
            <div className="h-full rounded-full bg-gradient-to-r from-accent to-accent2 transition-[width] duration-300" style={{ width: `${Math.round((progress ?? 0.05) * 100)}%` }} />
          </div>
        </div>
      )}
      {status === "available" && noteLines(notes).length > 0 && (
        <div className="py-3 text-[12.5px] leading-relaxed text-white/[0.72]">
          <div className="mb-1 text-[11.5px] uppercase tracking-wider text-white/60">What's new in {version}</div>
          {noteLines(notes).map((l, i) => <div key={i}>{l}</div>)}
        </div>
      )}
      <Line label="Check for updates automatically" desc="Looks for a new release a few seconds after start-up. Installing always waits for you; your library and settings are kept.">
        <Toggle on={auto} onChange={(v) => setSetting("autoUpdate", v)} label="Check for updates automatically" />
      </Line>
    </>
  );
}

function About() {
  const [info, setInfo] = useState<{ version: string; dataDir: string; formats: string[] } | null>(null);
  useEffect(() => { api.info().then(setInfo); }, []);
  return (
    <Card title="About HumbleBountyHunter">
      <div className="flex items-center gap-4 py-4">
        <Logo size={56} />
        <div>
          <div className="font-display text-[20px] font-semibold tracking-tight">Humble<span className="grad-text">BountyHunter</span></div>
          <div className="text-[12.5px] text-white/65">Version {info?.version} · formerly SONORA · Rust audio engine · Tauri 2</div>
        </div>
      </div>
      <UpdateLines />
      <Line label="Supported formats" desc={info?.formats.join(", ")}><span /></Line>
      <Line label="Data folder" desc={info?.dataDir}><span /></Line>
      <Line label="Starter collection" desc="Four original tracks synthesised for HumbleBountyHunter, CC0 public domain."><span /></Line>
      <Line label="Quit HumbleBountyHunter" desc="Stops playback and closes the tray icon."><button className="btn hover:!bg-rose-500/20" onClick={() => api.quit()}>Quit</button></Line>
    </Card>
  );
}
