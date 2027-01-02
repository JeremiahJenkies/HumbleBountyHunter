// Tidy up: merge copies of the same song, and fix names, genres and covers. Everything is shown
// before it is saved, and files are only changed if the listener has chosen that.
import { Check, ExternalLink, Loader2, Search, Sparkles, Square, Wand2 } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type DuplicateGroup, type FixCandidate, type FixMatch, type Track, type TrackDetails } from "../lib/api";
import { count, fmtTime } from "../lib/format";
import { quality } from "../lib/quality";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Empty, PageHeader, QualityBadge } from "../components/ui";

const folderOf = (t: Track) => t.path?.replace(/[\\/][^\\/]*$/, "").split(/[\\/]/).slice(-2).join(t.path?.includes("\\") ? "\\" : "/") ?? "";

function Copies({ onCount }: { onCount: (n: number) => void }) {
  const [groups, setGroups] = useState<DuplicateGroup[] | null>(null);
  const [keep, setKeep] = useState<Record<number, number>>({});
  const [hidden, setHidden] = useState(0);
  const [busy, setBusy] = useState(false);
  const v = useUi((s) => s.libraryVersion);
  const load = useCallback(() => {
    api.duplicates().then((g) => { setGroups(g); onCount(g.length); }).catch((e) => toast(String(e), "error"));
    api.hiddenCopies().then(setHidden).catch(() => {});
  }, [onCount]);
  useEffect(load, [load, v]);

  const merge = async (list: DuplicateGroup[]) => {
    setBusy(true);
    let n = 0;
    try {
      for (const g of list) {
        const k = keep[g.tracks[0].id] ?? g.tracks[0].id;
        const others = g.tracks.map((t) => t.id).filter((id) => id !== k);
        // The song that is playing or queued carries on as the kept copy.
        const p = usePlayer.getState();
        usePlayer.setState({ queue: p.queue.map((id) => (others.includes(id) ? k : id)) });
        n += await api.mergeTracks(k, others);
      }
      toast(`Merged ${count(n, "copy", "copies")}. The files are still on your drive.`, "success", 4500);
    } catch (e) {
      toast(String(e), "error", 6000);
    }
    setBusy(false);
    useUi.getState().bumpLibrary();
  };
  if (!groups) return <div className="grid place-items-center py-14"><Loader2 className="h-5 w-5 animate-spin text-white/60" /></div>;
  return (
    <>
      <div className="mb-4 flex flex-wrap items-center gap-3">
        <p className="min-w-0 flex-1 text-[13px] leading-relaxed text-white/70">
          {groups.length ? "Choose the copy to keep. Plays, playlists and favourites from the others move to it. The other files stay on your drive but leave your library." : "No song is in your library twice."}
          {hidden > 0 && <> {count(hidden, "merged copy", "merged copies")} left out. <button className="text-accent2 hover:underline" onClick={async () => { await api.unhideCopies(); toast("Bringing merged copies back…"); }}>Bring back</button></>}
        </p>
        {groups.length > 1 && <button className="btn-primary" disabled={busy} onClick={() => merge(groups)}>{busy ? <Loader2 className="h-4 w-4 animate-spin" /> : <Check className="h-4 w-4" />} Merge all {groups.length}</button>}
      </div>
      <div className="space-y-3">
        {groups.map((g) => {
          const k = keep[g.tracks[0].id] ?? g.tracks[0].id;
          return (
            <div key={g.tracks[0].id} className="rounded-2xl border border-white/[0.08] bg-white/[0.03] p-3">
              <div className="mb-1 flex items-center justify-between gap-3 px-2">
                <span className="text-[12px] text-white/65">{g.identical ? "Identical files" : "Same song, different files"}</span>
                <button className="btn h-8" disabled={busy} onClick={() => merge([g])}>Merge</button>
              </div>
              {g.tracks.map((t) => {
                const q = quality(t);
                return (
                  <label key={t.id} className={`grid cursor-pointer grid-cols-[20px_44px_minmax(0,1.4fr)_minmax(0,1fr)_84px_64px_56px] items-center gap-3 rounded-xl px-2 py-1.5 text-[13px] ${k === t.id ? "bg-white/[0.06]" : "hover:bg-white/[0.03]"}`}>
                    <input type="radio" name={`keep-${g.tracks[0].id}`} className="h-4 w-4 accent-[rgb(var(--accent2))]" checked={k === t.id} onChange={() => setKeep((m) => ({ ...m, [g.tracks[0].id]: t.id }))} aria-label={`Keep ${t.title} from ${folderOf(t)}`} />
                    <Artwork src={t.artwork} title={t.title} size={44} rounded="rounded-lg" />
                    <span className="min-w-0"><span className="block truncate font-medium">{t.title}</span><span className="block truncate text-[12px] text-white/65">{t.artist ?? "Unknown artist"}</span></span>
                    <span className="truncate text-[12px] text-white/65" title={t.path ?? ""}>{folderOf(t)}</span>
                    <span>{q && <QualityBadge q={q} />}</span>
                    <span className="text-right text-[12px] tabular-nums text-white/65">{t.playCount}×</span>
                    <span className="text-right text-[12px] tabular-nums text-white/65">{fmtTime(t.duration)}</span>
                  </label>
                );
              })}
            </div>
          );
        })}
      </div>
    </>
  );
}

type Row = FixCandidate & { state: "waiting" | "looking" | "done"; match: FixMatch | null; picked: boolean };
const NEEDS = { name: "name", artist: "artist", genre: "genre", cover: "cover" } as const;

/** What saving this row would change. */
function changes(r: Row): Partial<Record<keyof TrackDetails, string | number>> & { cover?: string } {
  const out: ReturnType<typeof changes> = {};
  const t = r.track;
  const m = r.match?.details;
  // Names come from tidying; the online match only fills gaps, so your own wording stays.
  const title = r.tidy.title, artist = r.tidy.artist ?? (t.artist ? null : m?.artist);
  if (title && title !== t.title) out.title = title;
  if (artist && artist !== t.artist) out.artist = artist;
  if (!t.album && m?.album) out.album = m.album;
  if (!t.genre && m?.genre) out.genre = m.genre;
  if (!t.year && m?.year) out.year = m.year;
  if (!t.artwork && r.match?.cover) out.cover = r.match.cover;
  return out;
}

function Details({ onCount }: { onCount: (n: number) => void }) {
  const [rows, setRows] = useState<Row[] | null>(null);
  const [running, setRunning] = useState(false);
  const [saving, setSaving] = useState(false);
  const stop = useRef(false);
  const write = useUi((s) => s.settings.writeTagsToFiles);
  useEffect(() => {
    api.fixCandidates().then((l) => { setRows(l.map((c) => ({ ...c, state: "waiting", match: null, picked: !!(c.tidy.title || c.tidy.artist) }))); onCount(l.length); }).catch((e) => toast(String(e), "error"));
    return () => { stop.current = true; };
  }, [onCount]);
  const update = (id: number, r: Partial<Row>) => setRows((l) => l!.map((x) => (x.track.id === id ? { ...x, ...r } : x)));

  const lookUp = async () => {
    stop.current = false;
    setRunning(true);
    let failed = 0;
    for (const r of rows!.filter((x) => x.state === "waiting")) {
      if (stop.current) break;
      update(r.track.id, { state: "looking" });
      try {
        const match = await api.fixLookup(r.track.id);
        update(r.track.id, { state: "done", match, picked: r.picked || (match?.confidence ?? 0) >= 75 });
        failed = 0;
      } catch (e) {
        update(r.track.id, { state: "waiting" });
        if (++failed >= 2) { toast(String(e), "error", 6000); break; }
      }
    }
    setRunning(false);
  };
  const saveAll = async () => {
    setSaving(true);
    let n = 0;
    for (const r of rows!.filter((x) => x.picked)) {
      const c = changes(r);
      if (!Object.keys(c).length) continue;
      try {
        await api.fixApply({ id: r.track.id, ...c } as Parameters<typeof api.fixApply>[0], write);
        await usePlayer.getState().refreshTrack(r.track.id);
        n++;
      } catch (e) { toast(`${r.track.title}: ${e}`, "error", 6000); }
    }
    setSaving(false);
    toast(`Fixed ${count(n, "song")}`, "success");
    useUi.getState().bumpLibrary();
    const l = await api.fixCandidates();
    onCount(l.length);
    setRows((old) => l.map((c) => ({ ...c, state: old?.find((x) => x.track.id === c.track.id)?.state === "done" ? "done" : "waiting", match: null, picked: false })));
  };

  if (!rows) return <div className="grid place-items-center py-14"><Loader2 className="h-5 w-5 animate-spin text-white/60" /></div>;
  if (!rows.length) return <Empty icon={<Sparkles className="h-7 w-7" />} title="Everything has a name, genre and cover" />;
  const waiting = rows.filter((r) => r.state === "waiting").length;
  const ready = rows.filter((r) => r.picked && Object.keys(changes(r)).length).length;
  const shown = [...rows].sort((a, b) => Number(Object.keys(changes(b)).length > 0) - Number(Object.keys(changes(a)).length > 0));
  return (
    <>
      <div className="mb-4 flex flex-wrap items-center gap-3">
        <p className="min-w-[280px] flex-1 text-[13px] leading-relaxed text-white/70">
          Names are tidied on this computer. Genres, albums and covers are looked up on MusicBrainz, an open music database: song titles and artists are sent there when you press Look up, about one song a second.
          {write ? " Changes are also written into your files." : " Your files aren't changed."}
        </p>
        {running
          ? <button className="btn" onClick={() => { stop.current = true; }}><Square className="h-3.5 w-3.5" fill="currentColor" /> Stop ({waiting} left)</button>
          : waiting > 0 && <button className="btn" onClick={lookUp}><Search className="h-4 w-4" /> Look up {count(waiting, "song")}</button>}
        <button className="btn-primary" disabled={!ready || saving} onClick={saveAll}>{saving ? <Loader2 className="h-4 w-4 animate-spin" /> : <Check className="h-4 w-4" />} Save {ready || ""}</button>
      </div>
      <div className="space-y-1">
        {shown.slice(0, 300).map((r) => {
          const c = changes(r);
          const any = Object.keys(c).length > 0;
          return (
            <label key={r.track.id} className={`grid grid-cols-[20px_44px_minmax(0,1fr)_minmax(0,1.5fr)] items-center gap-3 rounded-xl px-2 py-2 text-[13px] ${any ? "cursor-pointer hover:bg-white/[0.04]" : ""}`}>
              <input type="checkbox" className="h-4 w-4 accent-[rgb(var(--accent2))] disabled:opacity-30" disabled={!any} checked={any && r.picked} onChange={(e) => update(r.track.id, { picked: e.target.checked })} aria-label={`Fix ${r.track.title}`} />
              <Artwork src={r.track.artwork ?? null} title={r.track.title} size={44} rounded="rounded-lg" />
              <span className="min-w-0"><span className="block truncate font-medium">{r.track.title}</span><span className="block truncate text-[12px] text-white/65">{r.track.artist ?? "Unknown artist"}</span></span>
              <span className="min-w-0 text-[12.5px]">
                {any ? (
                  <span className="flex flex-wrap items-center gap-x-3 gap-y-0.5">
                    {c.title && <span className="text-white">{c.title}</span>}
                    {([["artist", c.artist], ["album", c.album], ["genre", c.genre], ["year", c.year]] as const).filter(([, x]) => x).map(([k, x]) => <span key={k} className="text-white/85"><span className="text-white/60">{k} </span>{x}</span>)}
                    {c.cover && <span className="text-white/85">+ cover</span>}
                    {r.match && <button type="button" className={`inline-flex items-center gap-1 ${r.match.confidence >= 75 ? "text-emerald-300" : "text-amber-300"}`} title="Open this recording on MusicBrainz" onClick={(e) => { e.preventDefault(); openUrl(r.match!.sourceUrl); }}>{r.match.confidence >= 75 ? "Sure match" : "Check this one"} <ExternalLink className="h-3 w-3" /></button>}
                  </span>
                ) : r.state === "looking" ? <span className="inline-flex items-center gap-2 text-white/70"><Loader2 className="h-3.5 w-3.5 animate-spin" /> Looking…</span>
                  : <span className="text-white/60">{r.state === "done" ? "Nothing certain found" : `Missing ${r.problems.map((p) => NEEDS[p]).join(", ")}`}</span>}
              </span>
            </label>
          );
        })}
      </div>
    </>
  );
}

export function TidyPage() {
  const [tab, setTab] = useState<"copies" | "details">("copies");
  const [n, setN] = useState<{ copies?: number; details?: number }>({});
  const onCopies = useCallback((x: number) => setN((s) => ({ ...s, copies: x })), []);
  const onDetails = useCallback((x: number) => setN((s) => ({ ...s, details: x })), []);
  return (
    <>
      <PageHeader title="Tidy up" subtitle="Merge copies and fix messy names, genres and covers." />
      <div className="mb-5 flex gap-1.5" role="tablist">
        <button role="tab" aria-selected={tab === "copies"} className={`chip h-8 ${tab === "copies" ? "chip-on" : ""}`} onClick={() => setTab("copies")}>Copies{n.copies != null && ` · ${n.copies}`}</button>
        <button role="tab" aria-selected={tab === "details"} className={`chip h-8 ${tab === "details" ? "chip-on" : ""}`} onClick={() => setTab("details")}><Wand2 className="h-3.5 w-3.5" /> Names, genres and covers{n.details != null && ` · ${n.details}`}</button>
      </div>
      <div className="-mx-2 min-h-0 flex-1 overflow-y-auto px-2 pb-4">{tab === "copies" ? <Copies onCount={onCopies} /> : <Details onCount={onDetails} />}</div>
    </>
  );
}
