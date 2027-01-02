// The public library: songs people made, or that are free to share. Listening and downloading
// happen here; sharing goes through a form on GitHub, and every song is checked before it appears.
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Download, Flag, Globe2, Loader2, Pause, Play, Search, Upload } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, type Track } from "../lib/api";
import { fmtTime } from "../lib/format";
import { usePreview } from "../lib/preview";
import { toast, useUi } from "../store/ui";
import { Artwork, Empty, Modal, PageHeader } from "../components/ui";

interface Shared { id: string; title: string; artist: string; genre: string | null; licence: string; source: string | null; url: string; ext: string; duration: number; added: string }
const REPO = "https://github.com/JeremiahJenkies/HumbleBountyHunter";
const LICENCES: [string, string, string][] = [
  ["CC-BY-4.0", "Share with credit", "Anyone may use it, if they name you"],
  ["CC-BY-NC-4.0", "Share with credit, not for money", "The same, but nobody may earn from it"],
  ["CC-BY-SA-4.0", "Share alike", "With your name, and changed versions stay free too"],
  ["CC-BY-NC-SA-4.0", "Share alike, not for money", "Both of the above"],
  ["CC0-1.0", "No conditions", "You give up your rights to it"],
];
const licenceName = (l: string) => l.replace(/-(\d)/, " $1").replace("CC-", "CC ");

function ShareSong({ open, close }: { open: boolean; close: () => void }) {
  const [q, setQ] = useState("");
  const [rows, setRows] = useState<Track[]>([]);
  const [t, setT] = useState<Track | null>(null);
  const [f, setF] = useState({ title: "", artist: "", genre: "", licence: "CC-BY-4.0", rights: "", source: "" });
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  useEffect(() => { if (open) { setT(null); setDone(null); setQ(""); } }, [open]);
  useEffect(() => {
    if (!open || t) return;
    const id = window.setTimeout(() => api.tracks({ search: q.trim() || undefined, sort: "added", desc: true, limit: 30 }).then((r) => setRows(r.rows.filter((x) => x.source === "local"))).catch(() => {}), 120);
    return () => window.clearTimeout(id);
  }, [q, open, t]);
  const go = async () => {
    setBusy(true);
    try { setDone(await invoke<string>("community_package", { share: { trackId: t!.id, ...f, source: f.source || null, genre: f.genre || null } })); }
    catch (e) { toast(String(e), "error", 7000); } finally { setBusy(false); }
  };
  const field = (k: "title" | "artist" | "genre" | "source", label: string, ph = "") => <label className="block text-[12.5px] text-white/75">{label}<input className="input mt-1" value={f[k]} placeholder={ph} maxLength={k === "source" ? 300 : 120} onChange={(e) => setF({ ...f, [k]: e.target.value })} /></label>;
  return (
    <Modal open={open} onClose={close} title={done ? "One step left" : "Share a song"} width={520}>
      {done ? (
        <div className="space-y-4 text-[13.5px] leading-relaxed text-white/80">
          <p>Your package is ready, and a form has opened in your browser. Drag <b className="text-white">{done.split(/[\\/]/).pop()}</b> from the folder that opened into the form and send it. You need a free GitHub account.</p>
          <p>The song shows up here once it has been listened to and approved.</p>
          <button className="btn-primary w-full" onClick={close}>Done</button>
        </div>
      ) : !t ? (
        <>
          <p className="mb-3 text-[13px] leading-relaxed text-white/75">Only music you made yourself, or that is free for everyone to share. Songs from Spotify, YouTube or an album can't go here, even slowed or sped up.</p>
          <div className="relative mb-2"><Search className="pointer-events-none absolute left-3.5 top-3 h-4 w-4 text-white/60" /><input autoFocus className="input pl-10" aria-label="Find the song to share" placeholder="Find the song" value={q} onChange={(e) => setQ(e.target.value)} /></div>
          <div className="-mx-1 h-[300px] overflow-y-auto px-1">{rows.map((x) => (
            <button key={x.id} className="row-btn" onClick={() => { setT(x); setF((o) => ({ ...o, title: x.title, artist: x.artist ?? "", genre: x.genre ?? "", rights: "", source: "" })); }}>
              <Artwork src={x.artwork} title={x.album ?? x.title} size={38} rounded="rounded-lg" /><span className="min-w-0 flex-1"><span className="block truncate text-[13px] font-medium">{x.title}</span><span className="block truncate text-[12px] text-white/65">{x.artist ?? "Unknown artist"}</span></span>
            </button>))}</div>
        </>
      ) : (
        <form className="space-y-3.5" onSubmit={(e) => { e.preventDefault(); void go(); }}>
          <div className="grid grid-cols-2 gap-3">{field("title", "Title")}{field("artist", "Artist")}</div>
          {field("genre", "Genre")}
          <fieldset className="space-y-1.5 text-[13px]"><legend className="mb-1 text-[12.5px] text-white/75">Whose song is it?</legend>
            {([["mine", "I made it myself"], ["allowed", "Someone else's, and its licence lets everyone share it"]] as const).map(([v, l]) => <label key={v} className="flex cursor-pointer items-center gap-2.5"><input type="radio" name="rights" className="accent-[rgb(var(--accent))]" checked={f.rights === v} onChange={() => setF({ ...f, rights: v })} />{l}</label>)}
          </fieldset>
          {f.rights === "allowed" && field("source", "Page that shows the licence", "https://")}
          <label className="block text-[12.5px] text-white/75">Licence<select className="input mt-1" value={f.licence} onChange={(e) => setF({ ...f, licence: e.target.value })}>{LICENCES.map(([id, l]) => <option key={id} value={id}>{l} ({licenceName(id)})</option>)}</select><span className="mt-1 block text-[12px] text-white/65">{LICENCES.find((l) => l[0] === f.licence)?.[2]}</span></label>
          <div className="flex gap-2 pt-1"><button type="button" className="btn h-10" onClick={() => setT(null)}>Back</button><button className="btn-primary h-10 flex-1" disabled={busy || !f.title.trim() || !f.artist.trim() || !f.rights || (f.rights === "allowed" && !f.source.trim())}>{busy ? <Loader2 className="h-4 w-4 animate-spin" /> : <Upload className="h-4 w-4" />} Make the package</button></div>
        </form>
      )}
    </Modal>
  );
}

export function CommunityPage() {
  const [songs, setSongs] = useState<Shared[] | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [sharing, setSharing] = useState(false);
  const [got, setGot] = useState<Set<string>>(new Set());
  const preview = usePreview();
  const load = () => { setFailed(null); setSongs(null); invoke<Shared[]>("community_list").then(setSongs).catch((e) => setFailed(String(e))); };
  useEffect(load, []);
  const shown = useMemo(() => { const k = q.trim().toLowerCase(); return (songs ?? []).filter((s) => !k || `${s.title} ${s.artist} ${s.genre ?? ""}`.toLowerCase().includes(k)); }, [songs, q]);
  const get = (s: Shared) => invoke("community_get", { id: s.id, format: useUi.getState().settings.downloadFormat }).then(() => { setGot((g) => new Set(g).add(s.id)); toast(`Getting “${s.title}”. It will be in your library in a moment.`, "success"); }).catch((e) => toast(String(e), "error", 6000));
  return (
    <>
      <PageHeader title="Community" subtitle="Songs people made and chose to share">
        <button className="btn-primary h-10 px-5" onClick={() => setSharing(true)}><Upload className="h-4 w-4" /> Share a song</button>
      </PageHeader>
      <div className="-mx-2 min-h-0 flex-1 overflow-y-auto px-2 pb-4">
        {failed ? <Empty icon={<Globe2 className="h-7 w-7" />} title="Can't reach the public library" body={failed} action={<button className="btn" onClick={load}>Try again</button>} />
          : !songs ? <div className="grid place-items-center py-16"><Loader2 className="h-5 w-5 animate-spin text-white/65" /></div>
          : !songs.length ? <Empty icon={<Globe2 className="h-7 w-7" />} title="Be the first to share a song" body="Made a beat or a track? Put it here for everyone who uses the app. Every song is checked before it appears." action={<button className="btn" onClick={() => setSharing(true)}>Share a song</button>} />
          : (
            <>
              <div className="relative mb-4 max-w-[420px]"><Search className="pointer-events-none absolute left-3.5 top-3 h-4 w-4 text-white/60" /><input className="input pl-10" aria-label="Search the public library" placeholder="Title, artist or genre" value={q} onChange={(e) => setQ(e.target.value)} /></div>
              {shown.map((s) => (
                <div key={s.id} className="group grid grid-cols-[44px_minmax(0,1fr)_auto_52px_auto] items-center gap-4 rounded-xl px-2 py-2 hover:bg-white/[0.05]">
                  <button className="relative" aria-label={preview.url === s.url ? `Stop ${s.title}` : `Listen to ${s.title}`} onClick={() => preview.toggle(s.url)}><Artwork title={s.title} size={44} rounded="rounded-lg" /><span className={`absolute inset-0 grid place-items-center rounded-lg bg-black/45 transition-opacity ${preview.url === s.url ? "" : "opacity-0 group-hover:opacity-100"}`}>{preview.url === s.url ? <Pause className="h-4 w-4" fill="currentColor" /> : <Play className="h-4 w-4" fill="currentColor" />}</span></button>
                  <div className="min-w-0"><div className="truncate text-[13.5px] font-medium">{s.title}</div><div className="truncate text-[12px] text-white/70">{[s.artist, s.genre].filter(Boolean).join(" · ")}</div></div>
                  <span className="rounded-md bg-white/[0.06] px-2 py-0.5 text-[11.5px] text-white/70">{licenceName(s.licence)}</span>
                  <span className="text-right text-[12px] tabular-nums text-white/65">{s.duration ? fmtTime(s.duration) : ""}</span>
                  <div className="flex items-center gap-1">
                    <button className="btn h-8" disabled={got.has(s.id)} onClick={() => get(s)}>{got.has(s.id) ? <Check className="h-3.5 w-3.5" /> : <Download className="h-3.5 w-3.5" />} {got.has(s.id) ? "Added" : "Get"}</button>
                    <button className="icon-btn h-8 w-8" aria-label={`Report ${s.title}`} title="Report: this song shouldn't be here" onClick={() => openUrl(`${REPO}/issues/new?title=${encodeURIComponent(`Report: ${s.title} (#${s.id})`)}`)}><Flag className="h-3.5 w-3.5" /></button>
                  </div>
                </div>
              ))}
              {!shown.length && <p className="px-2 text-[13px] text-white/65">No song matches that.</p>}
            </>
          )}
      </div>
      <ShareSong open={sharing} close={() => setSharing(false)} />
    </>
  );
}
