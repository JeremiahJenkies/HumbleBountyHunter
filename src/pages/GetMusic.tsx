// Get Music: free-to-keep music, your own links, and a converter. Everything lands in one tidy
// folder as Artist / Album / 01 - Title and shows up in the library by itself.
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as pick } from "@tauri-apps/plugin-dialog";
import { ArrowLeft, Check, Download, ExternalLink, FileAudio, FolderOpen, FolderTree, Link2, Loader2, Pause, Play, Search, TriangleAlert, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { on } from "../lib/api";
import { count, fmtTime } from "../lib/format";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Empty, PageHeader, Toggle } from "../components/ui";

type Format = "original" | "flac" | "mp3" | "wav";
interface Job { id: number; title: string; status: "waiting" | "downloading" | "converting" | "done" | "error" | "cancelled"; progress: number; message: string | null }
interface Item { id: string; title: string; artist: string | null; year: string | null; licence: string; licenceUrl: string; image: string; page: string }
interface ItemTrack { url: string; ext: string; bytes: number; duration: number | null; meta: { title: string | null; artist: string | null; album: string | null; trackNo: number | null } }

const err = (e: unknown) => toast(String(e), "error", 7000);
const busy = (j: Job) => j.status === "waiting" || j.status === "downloading" || j.status === "converting";
const mb = (b: number) => (b ? `${(b / 1048576).toFixed(b < 1e7 ? 1 : 0)} MB` : "");
const FORMATS: [Format, string, string][] = [["original", "Keep as is", "No conversion"], ["flac", "FLAC", "Lossless and smaller"], ["mp3", "MP3 320", "Plays everywhere"], ["wav", "WAV", "Uncompressed"]];

function Jobs() {
  const [jobs, setJobs] = useState<Job[]>([]);
  useEffect(() => {
    invoke<Job[]>("jobs_list").then(setJobs).catch(() => {});
    const un = on<Job>("job", (j) => setJobs((l) => (l.some((x) => x.id === j.id) ? l.map((x) => (x.id === j.id ? j : x)) : [...l, j])));
    return () => { un.then((f) => f()); };
  }, []);
  if (!jobs.length) return null;
  const left = jobs.filter(busy).length;
  const shown = [...jobs.filter(busy), ...jobs.filter((j) => !busy(j)).reverse()].slice(0, 60);
  const label: Record<Job["status"], string> = { waiting: "Waiting", downloading: "Downloading", converting: "Filing", done: "In your library", error: "", cancelled: "Cancelled" };
  return (
    <section className="glass mb-5 rounded-3xl p-5" aria-label="Progress">
      <div className="mb-2 flex items-center gap-2">
        <h2 className="mr-auto text-[14px] font-semibold" aria-live="polite">{left ? `${left} to go` : "All finished"}</h2>
        {left > 0 && <button className="btn h-8" onClick={() => invoke("jobs_cancel", { id: null })}>Cancel all</button>}
        {left < jobs.length && <button className="btn h-8" onClick={() => invoke("jobs_clear").then(() => setJobs((l) => l.filter(busy)))}>Clear finished</button>}
      </div>
      <div className="max-h-56 overflow-y-auto">
        {shown.map((j) => (
          <div key={j.id} className="flex items-center gap-3 py-1.5 text-[12.5px]">
            <span className="grid h-5 w-5 place-items-center">{j.status === "done" ? <Check className="h-4 w-4 text-emerald-300" /> : j.status === "error" ? <TriangleAlert className="h-4 w-4 text-rose-300" /> : j.status === "cancelled" ? <X className="h-4 w-4 text-white/60" /> : j.status === "waiting" ? <span className="h-1.5 w-1.5 rounded-full bg-white/35" /> : <Loader2 className="h-4 w-4 animate-spin text-accent2" />}</span>
            <span className="min-w-0 flex-1 truncate">{j.title}</span>
            <span className={`max-w-[50%] truncate text-right ${j.status === "error" ? "text-rose-200/80" : "text-white/65"}`} title={j.message ?? undefined}>{j.status === "error" ? j.message : label[j.status]}{busy(j) && j.progress > 0 && ` ${Math.round(j.progress * 100)}%`}</span>
            {busy(j) && <button className="icon-btn h-7 w-7" aria-label={`Cancel ${j.title}`} onClick={() => invoke("jobs_cancel", { id: j.id })}><X className="h-3.5 w-3.5" /></button>}
          </div>
        ))}
      </div>
    </section>
  );
}

const GENRES: [string, number][] = [["Lo-fi", 265], ["Hip-Hop", 18], ["Electronic", 195], ["Phonk", 330], ["House", 290], ["Drum and Bass", 345], ["Techno", 220], ["Ambient", 175], ["Chillout", 160], ["Rock", 5], ["Indie", 38], ["Pop", 310], ["Jazz", 45], ["Funk", 28], ["Classical", 240], ["Piano", 210]];

/** Listen before downloading: streams the file from the Internet Archive, unprocessed. */
function usePreview() {
  const [url, setUrl] = useState<string | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);
  const stop = () => { audio.current?.pause(); if (audio.current) audio.current.src = ""; audio.current = null; setUrl(null); };
  useEffect(() => {
    // The player and a preview never play over each other.
    const un = usePlayer.subscribe((s, was) => { if (audio.current && s.status.state === "playing" && was.status.state !== "playing") stop(); });
    return () => { un(); stop(); };
  }, []);
  const toggle = (u: string) => {
    if (url === u) { stop(); return; }
    stop();
    const p = usePlayer.getState();
    if (p.status.state === "playing") p.toggle();
    const a = new Audio(u);
    a.volume = Math.min(1, p.params.muted ? 0 : p.params.volume);
    a.onended = stop;
    a.onerror = () => { if (audio.current === a) { stop(); toast("That song can't be previewed. You can still download it.", "info"); } };
    audio.current = a;
    setUrl(u);
    a.play().catch(() => {});
  };
  return { url, toggle };
}

function FreeMusic({ format }: { format: Format }) {
  const [q, setQ] = useState("");
  const [asked, setAsked] = useState<{ q: string; genre: string | null; n: number } | null>(null);
  const [page, setPage] = useState(1);
  const [items, setItems] = useState<Item[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [openId, setOpenId] = useState<string | null>(null);
  const [tracks, setTracks] = useState<ItemTrack[] | null>(null);
  const [getting, setGetting] = useState<string | null>(null);
  const { explicitMusic } = useUi((s) => s.settings);
  const setSetting = useUi((s) => s.setSetting);
  const preview = usePreview();

  useEffect(() => {
    if (!asked) return;
    let live = true;
    setLoading(true);
    setFailed(null);
    invoke<{ total: number; items: Item[] }>("archive_search", { q: asked.q, page, genre: asked.genre, explicit: explicitMusic })
      .then((r) => { if (live) { setItems((l) => (page === 1 ? r.items : [...l, ...r.items])); setTotal(r.total); } })
      .catch((e) => live && setFailed(String(e))).finally(() => live && setLoading(false));
    return () => { live = false; };
  }, [asked, page, explicitMusic]);
  const ask = (text: string, genre: string | null) => { setPage(1); setItems([]); setOpenId(null); setAsked({ q: text, genre, n: Date.now() }); };
  const show = (id: string) => {
    if (openId === id) { setOpenId(null); return; }
    setOpenId(id);
    setTracks(null);
    invoke<ItemTrack[]>("archive_item", { id }).then((t) => setTracks(t)).catch((e) => { err(e); setOpenId(null); });
  };
  const get = (id: string, t: ItemTrack[]) => invoke<number>("archive_download", { id, urls: t.map((x) => x.url), format }).then((n) => toast(`Getting ${count(n, "song")}`, "success")).catch(err);
  const getAll = async (id: string) => {
    setGetting(id);
    try { await get(id, openId === id && tracks ? tracks : await invoke<ItemTrack[]>("archive_item", { id })); } catch (e) { err(e); }
    setGetting(null);
  };

  return (
    <>
      <form className="mb-4 flex gap-2" onSubmit={(e) => { e.preventDefault(); if (q.trim()) ask(q, null); }}>
        {asked && <button type="button" className="btn h-10" onClick={() => { setAsked(null); setQ(""); }}><ArrowLeft className="h-4 w-4" /> Genres</button>}
        <div className="relative flex-1"><Search className="pointer-events-none absolute left-3.5 top-3 h-4 w-4 text-white/60" /><input className="input pl-10" aria-label="Search free music" placeholder="Artist, album or style" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <button className="btn-primary h-10" disabled={!q.trim()}>Search</button>
      </form>
      {!asked ? (
        <>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-3">
            {GENRES.map(([g, h]) => (
              <button key={g} onClick={() => ask("", g)} className="flex h-[88px] items-end rounded-2xl p-4 text-left font-display text-[17px] font-semibold transition-[filter] hover:brightness-125"
                style={{ background: `linear-gradient(150deg, hsl(${h} 55% 36%), hsl(${(h + 45) % 360} 50% 20%))` }}>{g}</button>
            ))}
          </div>
          <p className="mt-5 text-[12.5px] leading-relaxed text-white/65">Free to keep: only music released under a Creative Commons or public-domain licence, from the Internet Archive. Each file remembers its licence.</p>
        </>
      ) : (
        <>
          <div className="mb-2 flex items-center gap-3">
            <h2 className="section-title mr-auto">{asked.genre ?? `“${asked.q.trim()}”`}</h2>
            <label className="flex cursor-pointer items-center gap-2 text-[12.5px] text-white/75">Show explicit titles <Toggle label="Show explicit titles" on={explicitMusic} onChange={(v) => { setPage(1); setSetting("explicitMusic", v); }} /></label>
          </div>
          {failed && <Empty icon={<TriangleAlert className="h-6 w-6" />} title="Couldn't search" body={failed} action={<button className="btn" onClick={() => ask(asked.q, asked.genre)}>Try again</button>} />}
          {items.map((i) => (
            <div key={i.id} className={`rounded-2xl ${openId === i.id ? "bg-white/[0.05]" : ""}`}>
              <div className="flex items-center gap-2 rounded-2xl pr-2 hover:bg-white/[0.05]">
                <button className="grid min-w-0 flex-1 grid-cols-[56px_minmax(0,1fr)_auto] items-center gap-3.5 px-2 py-2 text-left" aria-expanded={openId === i.id} onClick={() => show(i.id)}>
                  <Artwork src={i.image} title={i.title} size={56} rounded="rounded-xl" />
                  <div className="min-w-0"><div className="truncate text-[14px] font-medium">{i.title}</div><div className="truncate text-[12.5px] text-white/70">{[i.artist ?? "Unknown artist", i.year].filter(Boolean).join(" · ")}</div></div>
                  <span className="text-[11.5px] text-white/60">{i.licence}</span>
                </button>
                <button className="btn h-8 shrink-0" disabled={getting === i.id} onClick={() => getAll(i.id)} aria-label={`Download ${i.title}`}>{getting === i.id ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Download className="h-3.5 w-3.5" />} Download</button>
              </div>
              {openId === i.id && (
                <div className="px-3 pb-3 pl-[78px]">
                  {!tracks ? <Loader2 className="my-3 h-4 w-4 animate-spin text-white/60" /> : <>
                    {tracks.map((t) => {
                      const on = preview.url === t.url;
                      return (
                        <div key={t.url} className="flex items-center gap-3 border-t border-white/[0.06] py-1.5 text-[13px]">
                          <button className={`icon-btn h-8 w-8 ${on ? "bg-white text-ink-900 hover:bg-white hover:text-ink-900" : ""}`} aria-label={on ? "Stop the preview" : `Listen to ${t.meta.title}`} onClick={() => preview.toggle(t.url)}>{on ? <Pause className="h-3.5 w-3.5" fill="currentColor" /> : <Play className="ml-0.5 h-3.5 w-3.5" fill="currentColor" />}</button>
                          <span className={`min-w-0 flex-1 truncate ${on ? "text-accent2" : ""}`}>{t.meta.title}</span>
                          <span className="tabular-nums text-[12px] text-white/65">{[t.ext.toUpperCase(), mb(t.bytes), t.duration && fmtTime(t.duration)].filter(Boolean).join(" · ")}</span>
                          <button className="icon-btn h-8 w-8" aria-label={`Download ${t.meta.title}`} onClick={() => get(i.id, [t])}><Download className="h-3.5 w-3.5" /></button>
                        </div>
                      );
                    })}
                    <button className="mt-2 inline-flex items-center gap-1 text-[12.5px] text-white/70 hover:text-white" onClick={() => openUrl(i.page)}>About this release <ExternalLink className="h-3 w-3" /></button>
                  </>}
                </div>
              )}
            </div>
          ))}
          {loading && <div className="grid place-items-center py-8"><Loader2 className="h-5 w-5 animate-spin text-white/60" /></div>}
          {!loading && !failed && !items.length && <Empty icon={<Search className="h-6 w-6" />} title="Nothing found" body="Try fewer or different words." />}
          {!loading && page * 24 < total && items.length > 0 && <div className="flex justify-center py-4"><button className="btn" onClick={() => setPage((p) => p + 1)}>Show more</button></div>}
        </>
      )}
    </>
  );
}

function FromLink({ format }: { format: Format }) {
  const [url, setUrl] = useState("");
  const [mine, setMine] = useState(false);
  return (
    <form className="glass max-w-2xl rounded-3xl p-6" onSubmit={(e) => { e.preventDefault(); invoke("link_download", { url, format }).then(() => { setUrl(""); toast("Getting it", "success"); }).catch(err); }}>
      <h2 className="section-title">From a link</h2>
      <p className="mt-1 text-[12.5px] text-white/70">A direct link to an audio file: your own uploads, a Bandcamp or artist download, or anything else you're allowed to keep. Streaming sites such as YouTube, Spotify and TikTok don't allow downloads, so their links don't work here.</p>
      <input className="input mt-4" type="url" aria-label="Link to an audio file" placeholder="https://example.com/song.flac" value={url} onChange={(e) => setUrl(e.target.value)} />
      <label className="mt-3 flex cursor-pointer items-center gap-2.5 text-[13px] text-white/75"><input type="checkbox" className="h-4 w-4 accent-[rgb(var(--accent))]" checked={mine} onChange={(e) => setMine(e.target.checked)} /> I have the right to download this</label>
      <button className="btn-primary mt-4" disabled={!url.trim() || !mine}><Download className="h-4 w-4" /> Get it</button>
    </form>
  );
}

function ConvertFiles({ format }: { format: Format }) {
  const start = async (directory: boolean) => {
    const r = await pick(directory ? { directory: true, multiple: true } : { multiple: true, filters: [{ name: "Audio", extensions: ["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "aiff", "aif"] }] });
    const paths = Array.isArray(r) ? r : r ? [r] : [];
    if (!paths.length) return;
    invoke<number>("convert_start", { paths, format }).then((n) => toast(n ? `${count(n, "song")} queued` : "No songs to do there", n ? "success" : "info")).catch(err);
  };
  return (
    <div className="glass max-w-2xl rounded-3xl p-6">
      <h2 className="section-title">{format === "original" ? "Organise your files" : `Convert your files to ${format === "mp3" ? "MP3" : format.toUpperCase()}`}</h2>
      <p className="mt-1 text-[12.5px] text-white/70">{format === "original" ? "Copies songs into your music folder, sorted by artist and album." : "Makes new files in your music folder, with tags and cover kept."} Your originals stay exactly where and as they are.{format === "flac" && " Converting an MP3 to FLAC can't bring back quality it has already lost."}</p>
      <div className="mt-5 flex gap-2"><button className="btn-primary" onClick={() => start(false)}><FileAudio className="h-4 w-4" /> Choose files</button><button className="btn" onClick={() => start(true)}><FolderOpen className="h-4 w-4" /> Choose folders</button></div>
    </div>
  );
}

export function GetMusicPage() {
  const { settings, setSetting } = useUi();
  const [tab, setTab] = useState<"free" | "link" | "convert">("free");
  const [folder, setFolder] = useState("");
  useEffect(() => { invoke<string>("music_folder").then(setFolder).catch(() => {}); }, []);
  const format = settings.downloadFormat;
  const change = async () => {
    const r = await pick({ directory: true, title: "Folder for your music" });
    if (typeof r === "string") { setSetting("musicFolder", r); setFolder(r); }
  };
  return (
    <>
      <PageHeader title="Get Music" subtitle="Download free music, or convert and organise your own" />
      <div className="-mx-2 min-h-0 flex-1 overflow-y-auto px-2">
        <div className="mb-5 flex flex-wrap items-center gap-x-6 gap-y-3">
          <div className="flex gap-1.5" role="tablist">{([["free", "Free music", Search], ["link", "From a link", Link2], ["convert", "Convert & organise", FolderTree]] as const).map(([id, l, Icon]) => <button key={id} role="tab" aria-selected={tab === id} className={`chip h-8 ${tab === id ? "chip-on" : ""}`} onClick={() => setTab(id)}><Icon className="h-3.5 w-3.5" /> {l}</button>)}</div>
          <div className="flex items-center gap-1.5"><span className="label mr-1">Save as</span>{FORMATS.map(([id, l, d]) => <button key={id} title={d} aria-pressed={format === id} className={`chip ${format === id ? "chip-on" : ""}`} onClick={() => setSetting("downloadFormat", id)}>{l}</button>)}</div>
        </div>
        <button className="mb-5 flex max-w-full items-center gap-2 text-[12px] text-white/65 hover:text-white" onClick={change} title="Change folder"><FolderTree className="h-3.5 w-3.5 shrink-0" /><span className="truncate">{folder}\Artist\Album\01 - Title</span><span className="shrink-0 underline">Change</span></button>
        <Jobs />
        {tab === "free" ? <FreeMusic format={format} /> : tab === "link" ? <FromLink format={format} /> : <ConvertFiles format={format} />}
      </div>
    </>
  );
}
