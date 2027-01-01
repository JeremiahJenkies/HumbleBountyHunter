// Get Music: free-to-keep music, your own links, and a converter. Everything lands in one tidy
// folder as Artist / Album / 01 - Title and shows up in the library by itself.
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as pick } from "@tauri-apps/plugin-dialog";
import { Check, Download, ExternalLink, FileAudio, FolderOpen, FolderTree, Link2, Loader2, Search, TriangleAlert, X } from "lucide-react";
import { useEffect, useState } from "react";
import { on } from "../lib/api";
import { fmtTime } from "../lib/format";
import { toast, useUi } from "../store/ui";
import { Artwork, Empty, PageHeader } from "../components/ui";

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
            <span className="grid h-5 w-5 place-items-center">{j.status === "done" ? <Check className="h-4 w-4 text-emerald-300" /> : j.status === "error" ? <TriangleAlert className="h-4 w-4 text-rose-300" /> : j.status === "cancelled" ? <X className="h-4 w-4 text-white/35" /> : j.status === "waiting" ? <span className="h-1.5 w-1.5 rounded-full bg-white/35" /> : <Loader2 className="h-4 w-4 animate-spin text-accent2" />}</span>
            <span className="min-w-0 flex-1 truncate">{j.title}</span>
            <span className={`max-w-[50%] truncate text-right ${j.status === "error" ? "text-rose-200/80" : "text-white/45"}`} title={j.message ?? undefined}>{j.status === "error" ? j.message : label[j.status]}{busy(j) && j.progress > 0 && ` ${Math.round(j.progress * 100)}%`}</span>
            {busy(j) && <button className="icon-btn h-7 w-7" aria-label={`Cancel ${j.title}`} onClick={() => invoke("jobs_cancel", { id: j.id })}><X className="h-3.5 w-3.5" /></button>}
          </div>
        ))}
      </div>
    </section>
  );
}

function FreeMusic({ format }: { format: Format }) {
  const [q, setQ] = useState("");
  const [asked, setAsked] = useState("");
  const [page, setPage] = useState(1);
  const [items, setItems] = useState<Item[]>([]);
  const [total, setTotal] = useState(0);
  const [loading, setLoading] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [openId, setOpenId] = useState<string | null>(null);
  const [tracks, setTracks] = useState<ItemTrack[] | null>(null);

  useEffect(() => {
    let live = true;
    setLoading(true);
    setFailed(null);
    invoke<{ total: number; items: Item[] }>("archive_search", { q: asked, page })
      .then((r) => { if (live) { setItems((l) => (page === 1 ? r.items : [...l, ...r.items])); setTotal(r.total); } })
      .catch((e) => live && setFailed(String(e))).finally(() => live && setLoading(false));
    return () => { live = false; };
  }, [asked, page]);
  const show = (id: string) => {
    if (openId === id) { setOpenId(null); return; }
    setOpenId(id);
    setTracks(null);
    invoke<ItemTrack[]>("archive_item", { id }).then((t) => setTracks(t)).catch((e) => { err(e); setOpenId(null); });
  };
  const get = (id: string, t: ItemTrack[]) => invoke<number>("archive_download", { id, urls: t.map((x) => x.url), format }).then((n) => toast(`Getting ${n} song${n === 1 ? "" : "s"}`, "success")).catch(err);

  return (
    <>
      <form className="mb-4 flex gap-2" onSubmit={(e) => { e.preventDefault(); setPage(1); setAsked(q); }}>
        <div className="relative flex-1"><Search className="pointer-events-none absolute left-3.5 top-3 h-4 w-4 text-white/35" /><input className="input pl-10" aria-label="Search free music" placeholder="Artist, album or style, such as ambient, techno, piano" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <button className="btn-primary h-10">Search</button>
      </form>
      <p className="mb-4 text-[12px] text-white/40">From the Internet Archive. Only music its artists released under a Creative Commons or public-domain licence, so it's yours to keep. Each file remembers its licence and source.</p>
      {failed && <Empty icon={<TriangleAlert className="h-6 w-6" />} title="Couldn't search" body={failed} action={<button className="btn" onClick={() => { setPage(1); setAsked(asked.endsWith(" ") ? asked.trim() : `${asked} `); }}>Try again</button>} />}
      {items.map((i) => (
        <div key={i.id} className={`rounded-2xl ${openId === i.id ? "bg-white/[0.04]" : ""}`}>
          <button className="grid w-full grid-cols-[48px_minmax(0,1fr)_auto] items-center gap-3 rounded-2xl px-2 py-2 text-left hover:bg-white/[0.04]" aria-expanded={openId === i.id} onClick={() => show(i.id)}>
            <Artwork src={i.image} title={i.title} size={48} />
            <div className="min-w-0"><div className="truncate text-[13.5px] font-medium">{i.title}</div><div className="truncate text-[12px] text-white/50">{[i.artist ?? "Unknown artist", i.year].filter(Boolean).join(" · ")}</div></div>
            <span className="rounded-md bg-white/[0.06] px-1.5 py-px text-[10.5px] text-white/55">{i.licence}</span>
          </button>
          {openId === i.id && (
            <div className="px-3 pb-3 pl-[68px]">
              {!tracks ? <Loader2 className="my-3 h-4 w-4 animate-spin text-white/40" /> : <>
                <div className="flex items-center gap-3 py-2"><button className="btn-primary h-8" onClick={() => get(i.id, tracks)}><Download className="h-3.5 w-3.5" /> Get all {tracks.length}</button><button className="inline-flex items-center gap-1 text-[12px] text-white/50 hover:text-white" onClick={() => openUrl(i.page)}>Its page <ExternalLink className="h-3 w-3" /></button></div>
                {tracks.map((t) => (
                  <div key={t.url} className="flex items-center gap-3 border-t border-white/[0.04] py-1.5 text-[12.5px]">
                    <span className="w-5 text-right tabular-nums text-white/35">{t.meta.trackNo ?? ""}</span><span className="min-w-0 flex-1 truncate">{t.meta.title}</span>
                    <span className="tabular-nums text-white/40">{[t.ext.toUpperCase(), mb(t.bytes), t.duration && fmtTime(t.duration)].filter(Boolean).join(" · ")}</span>
                    <button className="icon-btn h-7 w-7" aria-label={`Get ${t.meta.title}`} onClick={() => get(i.id, [t])}><Download className="h-3.5 w-3.5" /></button>
                  </div>
                ))}
              </>}
            </div>
          )}
        </div>
      ))}
      {loading && <div className="grid place-items-center py-8"><Loader2 className="h-5 w-5 animate-spin text-white/40" /></div>}
      {!loading && !failed && !items.length && <Empty icon={<Search className="h-6 w-6" />} title="Nothing found" body="Try fewer or different words." />}
      {!loading && page * 24 < total && items.length > 0 && <div className="flex justify-center py-4"><button className="btn" onClick={() => setPage((p) => p + 1)}>Show more</button></div>}
    </>
  );
}

function FromLink({ format }: { format: Format }) {
  const [url, setUrl] = useState("");
  const [mine, setMine] = useState(false);
  return (
    <form className="glass max-w-2xl rounded-3xl p-6" onSubmit={(e) => { e.preventDefault(); invoke("link_download", { url, format }).then(() => { setUrl(""); toast("Getting it", "success"); }).catch(err); }}>
      <h2 className="section-title">From a link</h2>
      <p className="mt-1 text-[12.5px] text-white/50">A direct link to an audio file: your own uploads, a Bandcamp or artist download, or anything else you're allowed to keep. Streaming sites such as YouTube, Spotify and TikTok don't allow downloads, so their links don't work here.</p>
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
    invoke<number>("convert_start", { paths, format }).then((n) => toast(n ? `${n} song${n === 1 ? "" : "s"} queued` : "No songs to do there", n ? "success" : "info")).catch(err);
  };
  return (
    <div className="glass max-w-2xl rounded-3xl p-6">
      <h2 className="section-title">{format === "original" ? "Organise your files" : `Convert your files to ${format === "mp3" ? "MP3" : format.toUpperCase()}`}</h2>
      <p className="mt-1 text-[12.5px] text-white/50">{format === "original" ? "Copies songs into your music folder, sorted by artist and album." : "Makes new files in your music folder, with tags and cover kept."} Your originals stay exactly where and as they are.{format === "flac" && " Converting an MP3 to FLAC can't bring back quality it has already lost."}</p>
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
        <button className="mb-5 flex max-w-full items-center gap-2 text-[12px] text-white/45 hover:text-white" onClick={change} title="Change folder"><FolderTree className="h-3.5 w-3.5 shrink-0" /><span className="truncate">{folder}\Artist\Album\01 - Title</span><span className="shrink-0 underline">Change</span></button>
        <Jobs />
        {tab === "free" ? <FreeMusic format={format} /> : tab === "link" ? <FromLink format={format} /> : <ConvertFiles format={format} />}
      </div>
    </>
  );
}
