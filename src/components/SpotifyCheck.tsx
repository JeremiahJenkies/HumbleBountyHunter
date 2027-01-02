// "Do I have it?": compares a Spotify list with the library, plays what is there through the app's
// own player (where speed and effects work), and helps to find the rest legally.
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, ExternalLink, Loader2, Play, Search } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import { count, fmtTime } from "../lib/format";
import { mapTracks, spotify, type SpTrack } from "../store/spotify";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork } from "./ui";

const MAX = 2000;
/** Shops and services that sell or give away the file itself. */
export const shops = (t: Pick<SpTrack, "name" | "artists">): [string, string][] => {
  const q = encodeURIComponent(`${t.artists.split(",")[0]} ${t.name}`);
  return [["Bandcamp", `https://bandcamp.com/search?q=${q}&item_type=t`], ["Amazon", `https://www.amazon.com/s?k=${q}&i=digital-music`]];
};

/** `path` is a Spotify list of songs, or several lists one after the other. */
export function SpotifyCheck({ path, name }: { path: string; name: string }) {
  const [tracks, setTracks] = useState<SpTrack[]>([]);
  const [have, setHave] = useState<(number | null)[]>([]);
  const [loading, setLoading] = useState(true);
  const [note, setNote] = useState<string | null>(null);
  const [only, setOnly] = useState<"all" | "have" | "missing">("all");
  const [shown, setShown] = useState(100);
  const run = useRef(0);
  const libraryVersion = useUi((s) => s.libraryVersion);
  useEffect(() => {
    const id = ++run.current;
    setTracks([]); setHave([]); setNote(null); setLoading(true); setShown(100);
    (async () => {
      const all: SpTrack[] = [];
      try {
        for (let at = 0; at < MAX; at += 50) {
          const r = await spotify("GET", `${path}${path.includes("?") ? "&" : "?"}limit=50&offset=${at}`);
          if (run.current !== id) return;
          all.push(...mapTracks(r.items));
          setTracks([...all]);
          if (!r.next) break;
        }
      } catch {
        if (run.current === id) setNote(all.length ? "Spotify stopped answering, so this list isn't complete." : "Spotify doesn't let apps list these songs. It works for your liked songs and for playlists you made.");
      }
      if (run.current === id) setLoading(false);
    })();
    return () => { run.current++; };
  }, [path]);
  useEffect(() => {
    if (!tracks.length) return;
    let live = true;
    api.findInLibrary(tracks.map((t) => ({ title: t.name, artist: t.artists, secs: t.durationMs / 1000 }))).then((h) => live && setHave(h)).catch((e) => toast(String(e), "error"));
    return () => { live = false; };
  }, [tracks, libraryVersion]);

  const n = have.filter((h) => h != null).length;
  const rows = useMemo(() => tracks.map((t, i) => ({ t, id: have[i] ?? null })).filter((r) => only === "all" || (only === "have") === (r.id != null)), [tracks, have, only]);
  const mine = have.filter((h): h is number => h != null);
  const free = (t: SpTrack) => { useUi.setState({ search: `${t.artists.split(",")[0]} ${t.name}` }); useUi.getState().go({ name: "search", q: `${t.artists.split(",")[0]} ${t.name}` }); };
  return (
    <>
      <div className="glass mb-5 flex flex-wrap items-center gap-x-6 gap-y-4 rounded-3xl p-5">
        <div className="min-w-[220px] flex-1">
          <div className="text-[13px] text-white/70">{name}</div>
          <div className="mt-0.5 font-display text-[20px] font-semibold" aria-live="polite">{tracks.length ? <>You have {n} of {count(tracks.length, "song")}</> : loading ? "Looking through your list…" : "No songs here"}</div>
          <div className="mt-3 h-1.5 overflow-hidden rounded-full bg-white/10" aria-hidden><div className="h-full rounded-full bg-gradient-to-r from-accent to-accent2 transition-[width] duration-500" style={{ width: `${tracks.length ? (n / tracks.length) * 100 : 0}%` }} /></div>
        </div>
        {loading && <Loader2 className="h-4 w-4 animate-spin text-white/65" />}
        <button className="btn-primary h-10 px-5" disabled={!mine.length} onClick={() => usePlayer.getState().playTracks(mine)}><Play className="h-4 w-4" fill="currentColor" /> Play mine with my sound</button>
      </div>
      {note && <p className="mb-4 text-[13px] text-white/70" role="status">{note}</p>}
      {tracks.length > 0 && <div className="mb-3 flex gap-1.5">{([["all", "All"], ["have", `Have (${n})`], ["missing", `Missing (${tracks.length - n})`]] as const).map(([k, l]) => <button key={k} aria-pressed={only === k} className={`chip h-8 ${only === k ? "chip-on" : ""}`} onClick={() => setOnly(k)}>{l}</button>)}</div>}
      {rows.slice(0, shown).map(({ t, id }, i) => (
        <div key={`${t.uri}-${i}`} className="group grid grid-cols-[40px_minmax(0,1fr)_auto_48px] items-center gap-3 rounded-xl px-2 py-1.5 hover:bg-white/[0.05]">
          <Artwork src={t.image} title={t.name} size={40} rounded="rounded" />
          <div className="min-w-0"><div className="truncate text-[13.5px] font-medium">{t.name}</div><div className="truncate text-[12px] text-white/70">{t.artists}</div></div>
          {id != null ? (
            <button className="chip h-7 text-emerald-200" onClick={() => usePlayer.getState().playTracks(rows.filter((r) => r.id != null).map((r) => r.id!), rows.filter((r) => r.id != null).findIndex((r) => r.id === id))}><Check className="h-3.5 w-3.5" /> Play my copy</button>
          ) : (
            <div className="flex items-center gap-1.5">
              <button className="chip h-7" title="Look on Jamendo and other free, legal sources" onClick={() => free(t)}><Search className="h-3 w-3" /> Free copy</button>
              {shops(t).map(([l, u]) => <button key={l} className="chip h-7 px-2.5" title={`Look for it on ${l}`} onClick={() => openUrl(u)}>{l} <ExternalLink className="h-3 w-3" /></button>)}
            </div>
          )}
          <span className="text-right text-[12px] tabular-nums text-white/65">{fmtTime(t.durationMs / 1000)}</span>
        </div>
      ))}
      {rows.length > shown && <div className="flex justify-center py-4"><button className="btn" onClick={() => setShown((s) => s + 200)}>Show more</button></div>}
    </>
  );
}
