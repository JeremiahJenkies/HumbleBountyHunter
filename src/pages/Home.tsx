// Home and Discover.
import { Clock, Cloud, Compass, FolderPlus, Heart, Play, Shuffle, Sparkles, TrendingUp } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState, type ReactNode } from "react";
import { api, type Genre, type HomeData, type Track } from "../lib/api";
import { fmtLong, fmtSpeed, fmtTime } from "../lib/format";
import { usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { Artwork, Empty, PageHeader, ScrollRow } from "../components/ui";

export function TrackCard({ t, onPlay }: { t: Track; onPlay: () => void }) {
  return (
    <button onClick={onPlay} className="group w-[168px] shrink-0 rounded-2xl p-2.5 text-left transition hover:bg-white/[0.05]">
      <div className="relative">
        <Artwork src={t.artwork} title={t.album ?? t.title} size="100%" rounded="rounded-xl" className="aspect-square shadow-lg" />
        <span className="absolute bottom-2 right-2 grid h-10 w-10 translate-y-2 place-items-center rounded-full bg-gradient-to-br from-accent to-accent2 opacity-0 shadow-glow transition group-hover:translate-y-0 group-hover:opacity-100">
          <Play className="ml-0.5 h-4 w-4" fill="currentColor" />
        </span>
      </div>
      <div className="mt-2.5 truncate text-[13px] font-semibold">{t.title}</div>
      <div className="truncate text-[12px] text-white/45">{t.artist ?? t.scUser ?? "Unknown artist"}</div>
    </button>
  );
}

export function Shelf({ title, icon, tracks, action }: { title: string; icon: ReactNode; tracks: Track[]; action?: ReactNode }) {
  const play = usePlayer((s) => s.playTracks);
  if (!tracks.length) return null;
  return (
    <section className="mb-8">
      <div className="mb-2 flex items-center justify-between px-1">
        <h2 className="section-title flex items-center gap-2"><span className="text-accent2">{icon}</span>{title}</h2>
        {action}
      </div>
      <ScrollRow className="-mx-2.5 flex gap-1 overflow-x-auto pb-2">
        {tracks.map((t, i) => <TrackCard key={`${t.id}-${i}`} t={t} onPlay={() => play(tracks.map((x) => x.id), i)} />)}
      </ScrollRow>
    </section>
  );
}

export async function pickFolders() {
  const sel = await open({ directory: true, multiple: true, title: "Add music folders" });
  const paths = Array.isArray(sel) ? sel : sel ? [sel] : [];
  if (paths.length) await api.addFolders(paths as string[]);
}

export function HomePage() {
  const [data, setData] = useState<HomeData | null>(null);
  const v = useUi((s) => s.libraryVersion);
  const go = useUi((s) => s.go);
  const p = usePlayer();
  useEffect(() => { api.home().then(setData).catch(() => {}); }, [v]);
  const hour = new Date().getHours();
  const greet = hour < 5 ? "Late night session" : hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";

  if (data && data.stats.tracks === 0 && !data.favourites.length) {
    return (
      <>
        <PageHeader title={greet} subtitle="Let's build your library." />
        <Empty icon={<FolderPlus className="h-7 w-7" />} title="Import your music" body="Add folders with MP3, FLAC, WAV, AAC/M4A, OGG or Opus files. HumbleBountyHunter scans them in the background — thousands of tracks are fine." action={<div className="flex gap-2"><button className="btn-primary" onClick={pickFolders}>Add a folder</button><button className="btn" onClick={() => go({ name: "soundcloud" })}><Cloud className="h-4 w-4" /> Explore SoundCloud</button></div>} />
      </>
    );
  }

  return (
    <>
      <div className="glass relative mb-8 overflow-hidden rounded-[28px] p-7">
        <div className="absolute -right-20 -top-24 h-72 w-72 rounded-full bg-accent/30 blur-[90px]" />
        <div className="absolute -bottom-24 right-40 h-64 w-64 rounded-full bg-accent2/20 blur-[90px]" />
        <div className="relative flex flex-wrap items-end justify-between gap-6">
          <div>
            <div className="label mb-2">{greet}</div>
            <h1 className="font-display text-[34px] font-semibold leading-tight tracking-tight">Your music, at <span className="grad-text">your speed.</span></h1>
            <p className="mt-2 max-w-xl text-[13.5px] text-white/55">
              {data ? `${data.stats.tracks.toLocaleString()} tracks · ${data.stats.artists} artist${data.stats.artists === 1 ? "" : "s"} · ${fmtLong(data.stats.duration)} of music` : "Loading your library…"}
            </p>
            <div className="mt-5 flex flex-wrap gap-2">
              <button className="btn-primary h-10 px-5" onClick={async () => { const ids = await api.trackIds({ sort: "title" }); if (!p.shuffle) p.toggleShuffle(); p.playTracks(ids, Math.floor(Math.random() * ids.length)); }}>
                <Shuffle className="h-4 w-4" /> Shuffle library
              </button>
              <button className="btn h-10" onClick={() => go({ name: "nowplaying" })}>Now Playing · {fmtSpeed(p.params.speed)}</button>
            </div>
          </div>
          <div className="grid grid-cols-3 gap-2">
            {[["Speed", fmtSpeed(p.params.speed)], ["Sound", p.params.bypass ? "Original" : p.params.speed === 1 && p.params.semitones === 0 ? "Untouched" : p.params.preservePitch ? "Pitch kept" : "Vinyl"], ["Favourites", String(data?.stats.favourites ?? 0)]].map(([k, val]) => (
              <div key={k} className="rounded-2xl border border-white/[0.07] bg-white/[0.04] px-4 py-3">
                <div className="label">{k}</div>
                <div className="font-display text-[18px] font-semibold">{val}</div>
              </div>
            ))}
          </div>
        </div>
      </div>

      {data && (
        <>
          <Shelf title="Recently played" icon={<Clock className="h-5 w-5" />} tracks={data.recentlyPlayed} action={<button className="text-[12px] text-white/45 hover:text-white" onClick={() => go({ name: "recent" })}>History</button>} />
          {data.playlists.length > 0 && (
            <section className="mb-8">
              <h2 className="section-title mb-3 px-1">Your playlists</h2>
              <div className="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-2.5">
                {data.playlists.slice(0, 6).map((pl) => (
                  <button key={pl.id} onClick={() => go({ name: "playlist", id: pl.id })} className="glass flex items-center gap-3 rounded-2xl p-2.5 text-left transition hover:bg-white/[0.07]">
                    <Artwork src={pl.artworks[0]} title={pl.name} size={52} />
                    <div className="min-w-0"><div className="truncate font-semibold">{pl.name}</div><div className="text-[12px] text-white/45">{pl.trackCount} tracks · {fmtTime(pl.duration)}</div></div>
                  </button>
                ))}
              </div>
            </section>
          )}
          <Shelf title="Recommended from your library" icon={<Sparkles className="h-5 w-5" />} tracks={data.recommended} />
          <Shelf title="Recently imported" icon={<FolderPlus className="h-5 w-5" />} tracks={data.recentlyAdded} />
          <Shelf title="Favourites" icon={<Heart className="h-5 w-5" />} tracks={data.favourites} />
          <Shelf title="Most played" icon={<TrendingUp className="h-5 w-5" />} tracks={data.mostPlayed} />
          <section className="glass mb-8 flex items-center justify-between gap-4 rounded-3xl p-5">
            <div className="flex items-center gap-4">
              <span className="grid h-12 w-12 place-items-center rounded-2xl bg-orange-500/15 text-orange-300"><Cloud className="h-6 w-6" /></span>
              <div><div className="font-display text-[16px] font-semibold">Discover on SoundCloud</div><div className="text-[12.5px] text-white/50">Search millions of tracks through the official API, side by side with your library.</div></div>
            </div>
            <button className="btn" onClick={() => go({ name: "soundcloud" })}>Open SoundCloud</button>
          </section>
        </>
      )}
    </>
  );
}

export function DiscoverPage() {
  const [genres, setGenres] = useState<Genre[]>([]);
  const [shelves, setShelves] = useState<{ genre: string; tracks: Track[] }[]>([]);
  const [short, setShort] = useState<Track[]>([]);
  const [unplayed, setUnplayed] = useState<Track[]>([]);
  const go = useUi((s) => s.go);
  const v = useUi((s) => s.libraryVersion);
  useEffect(() => {
    api.genres().then(async (g) => {
      setGenres(g);
      const top = g.slice(0, 5);
      setShelves(await Promise.all(top.map(async (x) => ({ genre: x.genre, tracks: (await api.tracks({ genre: x.genre, sort: "plays", desc: true, limit: 16 })).rows }))));
    });
    api.tracks({ maxDuration: 180, sort: "added", desc: true, limit: 16 }).then((r) => setShort(r.rows));
    api.tracks({ sort: "plays", desc: false, limit: 16 }).then((r) => setUnplayed(r.rows.filter((t) => t.playCount === 0)));
  }, [v]);
  return (
    <>
      <PageHeader title="Discover" subtitle="Explore your library by mood, genre and length." />
      {genres.length > 0 && (
        <div className="mb-8 flex flex-wrap gap-2">
          {genres.slice(0, 24).map((g, i) => (
            <button key={g.genre} onClick={() => go({ name: "library", tab: "tracks", genre: g.genre })}
              className="rounded-2xl px-4 py-3 text-left transition hover:scale-[1.02]"
              style={{ background: `linear-gradient(135deg, hsl(${(i * 47 + 250) % 360} 65% 42% / 0.55), hsl(${(i * 47 + 300) % 360} 70% 30% / 0.35))` }}>
              <div className="font-display text-[14px] font-semibold">{g.genre}</div>
              <div className="text-[11.5px] text-white/60">{g.count} tracks</div>
            </button>
          ))}
        </div>
      )}
      <Shelf title="Haven't played yet" icon={<Compass className="h-5 w-5" />} tracks={unplayed} />
      <Shelf title="Quick ones (under 3 minutes)" icon={<Clock className="h-5 w-5" />} tracks={short} />
      {shelves.map((s) => <Shelf key={s.genre} title={s.genre} icon={<Sparkles className="h-5 w-5" />} tracks={s.tracks} />)}
      {!genres.length && <Empty icon={<Compass className="h-7 w-7" />} title="Nothing to discover yet" body="Import music with genre tags and HumbleBountyHunter will build shelves here." action={<button className="btn-primary" onClick={pickFolders}>Add a folder</button>} />}
    </>
  );
}
