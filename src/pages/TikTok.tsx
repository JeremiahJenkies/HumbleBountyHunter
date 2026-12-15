// TikTok Favourites: import TikTok's official data export and match your favourite sounds to
// songs you can actually play (your library, Jamendo). Nothing is downloaded from TikTok.
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, FileJson, ListPlus, Loader2, Play, RefreshCw, Trash2 } from "lucide-react";
import { useRef, useState } from "react";
import { api, type UnifiedTrack } from "../lib/api";
import { isGoodMatch, parseTikTokExport, soundQuery, type TikTokSound } from "../lib/tiktok";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Empty, PageHeader } from "../components/ui";
import { ProviderBadge } from "../components/UnifiedTracks";

export interface TikTokEntry extends TikTokSound { match: UnifiedTrack | null; checked: boolean }
export interface TikTokSaved { importedAt: number; likedVideos: number; favouriteVideos: number; sounds: TikTokEntry[] }

async function matchSound(s: TikTokSound): Promise<UnifiedTrack | null> {
  if (s.original) return null;
  const q = soundQuery(s.name);
  if (!q) return null;
  const r = await api.searchAll(q, { providers: ["local", "jamendo"] });
  return r.tracks.find((t) => (t.availability === "playable" || t.availability === "preview") && isGoodMatch(s.name, t.title, t.artist)) ?? null;
}

export function TikTokPage() {
  const { settings, setSetting } = useUi();
  const saved = settings.tiktokImport;
  const save = (v: TikTokSaved | null) => setSetting("tiktokImport", v);
  const fileRef = useRef<HTMLInputElement>(null);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const playUnified = usePlayer((s) => s.playUnified);

  const runMatching = async (base: TikTokSaved) => {
    const todo = base.sounds.map((s, i) => ({ s, i })).filter(({ s }) => !s.original);
    setProgress({ done: 0, total: todo.length });
    const out = [...base.sounds];
    let done = 0;
    // A few at a time so sources aren't flooded.
    const worker = async () => {
      while (todo.length) {
        const { s, i } = todo.shift()!;
        try { out[i] = { ...s, match: await matchSound(s), checked: true }; } catch { out[i] = { ...s, checked: true }; }
        done++;
        setProgress({ done, total: out.filter((x) => !x.original).length });
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    const next = { ...base, sounds: out };
    save(next);
    setProgress(null);
    const n = out.filter((x) => x.match).length;
    toast(`Matched ${n} of ${out.length} favourite sounds`, "info", 3500);
  };

  const onFile = async (f: File | undefined) => {
    if (!f) return;
    try {
      const data = JSON.parse(await f.text());
      const r = parseTikTokExport(data);
      if (!r.sounds.length) {
        toast(r.likedVideos ? "This export has liked videos but no favourite sounds. Liked videos don't say which sound they use, so they can't be matched." : "No favourite sounds found. Request your TikTok data in JSON format with “All data” selected.", "error", 7000);
        return;
      }
      const base: TikTokSaved = { importedAt: Date.now(), likedVideos: r.likedVideos, favouriteVideos: r.favouriteVideos, sounds: r.sounds.map((s) => ({ ...s, match: null, checked: false })) };
      save(base);
      await runMatching(base);
    } catch (e) {
      toast(`Couldn't read that file: ${String(e).slice(0, 120)}`, "error", 6000);
    }
  };

  const matched = saved?.sounds.filter((s) => s.match) ?? [];
  const asPlaylist = async () => {
    if (!matched.length) return;
    try {
      const ids = await api.providersRemember(matched.map((s) => s.match!));
      const id = await api.createPlaylist("TikTok Favourites", ids, "Favourite sounds from my TikTok data export, matched in HumbleBountyHunter");
      useUi.getState().bumpLibrary();
      toast(`Created “TikTok Favourites” with ${ids.length} songs`, "success");
      useUi.getState().go({ name: "playlist", id });
    } catch (e) {
      toast(String(e), "error");
    }
  };

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="TikTok Favourites" subtitle="Bring the sounds you favourited on TikTok into HumbleBountyHunter, matched to songs in your library and on Jamendo.">
        <input ref={fileRef} type="file" accept=".json,application/json" className="hidden" onChange={(e) => { onFile(e.target.files?.[0]); e.target.value = ""; }} />
        <button className="btn-primary" disabled={!!progress} onClick={() => fileRef.current?.click()}><FileJson className="h-4 w-4" /> {saved ? "Import a newer export" : "Import TikTok data"}</button>
      </PageHeader>

      <div className="glass mb-5 grid gap-4 rounded-3xl p-6 md:grid-cols-3">
        {[
          ["1", "Request your data", "In TikTok: Profile → ☰ → Settings and privacy → Account → Download your data. Choose All data and JSON."],
          ["2", "Download the file", "TikTok prepares it within a few days. Unzip it and find user_data_tiktok.json (or user_data.json)."],
          ["3", "Import it here", "HumbleBountyHunter reads the favourite-sound names and finds the songs. Nothing is downloaded from TikTok."],
        ].map(([n, t, d]) => (
          <div key={n} className="flex gap-3">
            <span className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-gradient-to-br from-accent to-accent2 text-[13px] font-bold">{n}</span>
            <div><div className="text-[13.5px] font-semibold">{t}</div><div className="text-[12px] leading-snug text-white/45">{d}</div></div>
          </div>
        ))}
      </div>

      {progress && (
        <div className="glass mb-5 rounded-2xl p-4">
          <div className="mb-2 flex items-center gap-2 text-[13px]"><Loader2 className="h-4 w-4 animate-spin" /> Matching sounds… {progress.done} / {progress.total}</div>
          <div className="h-1.5 overflow-hidden rounded-full bg-white/[0.06]"><div className="h-full bg-gradient-to-r from-accent to-accent2 transition-all" style={{ width: `${progress.total ? (progress.done / progress.total) * 100 : 0}%` }} /></div>
        </div>
      )}

      {!saved && !progress && <Empty icon={<FileJson className="h-7 w-7" />} title="No TikTok data imported yet" body="Import your export to see your favourite sounds here." />}

      {saved && (
        <>
          <div className="mb-4 flex flex-wrap items-center gap-3">
            <div className="text-[13px] text-white/60">
              <span className="font-semibold text-white">{matched.length}</span> of {saved.sounds.length} sounds matched
              {saved.likedVideos > 0 && <span className="text-white/40"> · {saved.likedVideos} liked videos (no sound info in the export)</span>}
            </div>
            <div className="flex-1" />
            <button className="btn" disabled={!matched.length} onClick={() => playUnified(matched.map((s) => s.match!), 0)}><Play className="h-4 w-4" /> Play matches</button>
            <button className="btn" disabled={!matched.length} onClick={asPlaylist}><ListPlus className="h-4 w-4" /> Save as playlist</button>
            <button className="btn" disabled={!!progress} onClick={() => runMatching(saved)} title="Search again, e.g. after adding music or connecting Jamendo"><RefreshCw className="h-4 w-4" /> Match again</button>
            <button className="icon-btn" aria-label="Remove imported data" onClick={() => save(null)}><Trash2 className="h-4 w-4" /></button>
          </div>
          <div className="divide-y divide-white/[0.04]">
            {saved.sounds.map((s) => (
              <div key={s.id} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)_auto] items-center gap-4 px-2 py-2.5">
                <div className="min-w-0">
                  <div className="truncate text-[13.5px] font-medium">{s.name}</div>
                  <div className="text-[11.5px] text-white/35">{s.date ? `Favourited ${s.date.slice(0, 10)}` : "TikTok sound"}</div>
                </div>
                {s.match ? (
                  <button className="flex min-w-0 items-center gap-3 rounded-xl p-1 text-left hover:bg-white/[0.04]" onClick={() => playUnified([s.match!], 0)}>
                    <Artwork src={s.match.artwork} title={s.match.title} size={36} rounded="rounded-lg" />
                    <span className="min-w-0"><span className="block truncate text-[13px]">{s.match.title}</span><span className="block truncate text-[11.5px] text-white/45">{s.match.artist ?? "Unknown artist"}</span></span>
                    <ProviderBadge t={s.match} />
                  </button>
                ) : (
                  <div className="text-[12px] text-white/35">{s.original ? "Creator's original sound — not a released song" : s.checked ? "Not found in your library or on Jamendo" : "Waiting to match"}</div>
                )}
                <button className="icon-btn h-8 w-8" aria-label={`Open ${s.name} on TikTok`} title="Open on TikTok" onClick={() => openUrl(s.link)}><ExternalLink className="h-3.5 w-3.5" /></button>
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
