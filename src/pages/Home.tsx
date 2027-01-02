// Home: carry on with the song you were hearing, then picks that explain themselves.
import { Clock, FolderPlus, Gauge, Heart, Pause, Play, Shuffle, Sparkles, TrendingUp } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState, type ReactNode } from "react";
import { api, type HomeData, type Track } from "../lib/api";
import { count, fmtLong, fmtSpeed, fmtTime } from "../lib/format";
import { SNAPS } from "../lib/speed";
import { heardSpeed, usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { useLivePosition } from "../components/PlayerBar";
import { WaveSeek } from "../components/Visual";
import { Artwork, Empty, PageHeader, ScrollRow } from "../components/ui";

export function TrackCard({ t, note, onPlay }: { t: Track; note?: string; onPlay: () => void }) {
  return (
    <button onClick={onPlay} className="group flex w-[168px] shrink-0 flex-col rounded-2xl p-2.5 text-left transition-colors hover:bg-white/[0.05]">
      <div className="relative w-full">
        <Artwork src={t.artwork} title={t.album ?? t.title} size="100%" rounded="rounded-xl" className="shadow-lg" />
        <span className="absolute bottom-2 right-2 grid h-10 w-10 place-items-center rounded-full bg-white text-ink-900 opacity-0 shadow-lg transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
          <Play className="ml-0.5 h-4 w-4" fill="currentColor" />
        </span>
      </div>
      <div className="mt-2.5 w-full truncate text-[13px] font-semibold">{t.title}</div>
      <div className="w-full truncate text-[12px] text-white/65">{t.artist ?? t.scUser ?? "Unknown artist"}</div>
      {note && <div className="mt-1 line-clamp-2 text-[11.5px] leading-snug text-white/60" title={note}>{note}</div>}
    </button>
  );
}

export function Shelf({ title, icon, tracks, notes, action, onPlay }: { title: string; icon: ReactNode; tracks: Track[]; notes?: string[]; action?: ReactNode; onPlay?: (i: number) => void }) {
  const play = usePlayer((s) => s.playTracks);
  if (!tracks.length) return null;
  return (
    <section className="mb-7">
      <div className="mb-2 flex items-center justify-between px-1">
        <h2 className="section-title flex items-center gap-2"><span className="text-accent2">{icon}</span>{title}</h2>
        {action}
      </div>
      <ScrollRow className="-mx-2.5 flex gap-1 overflow-x-auto pb-2">
        {tracks.map((t, i) => <TrackCard key={`${t.id}-${i}`} t={t} note={notes?.[i]} onPlay={() => (onPlay ? onPlay(i) : play(tracks.map((x) => x.id), i))} />)}
      </ScrollRow>
    </section>
  );
}

export async function pickFolders() {
  const sel = await open({ directory: true, multiple: true, title: "Add music folders" });
  const paths = Array.isArray(sel) ? sel : sel ? [sel] : [];
  if (paths.length) await api.addFolders(paths as string[]);
}

async function shuffleAll() {
  const ids = await api.trackIds({ sort: "title" });
  const p = usePlayer.getState();
  if (!p.shuffle) p.toggleShuffle();
  if (ids.length) p.playTracks(ids, Math.floor(Math.random() * ids.length));
}

/** The song in hand: cover, waveform and speed in one place. */
function Continue({ t }: { t: Track }) {
  const go = useUi((s) => s.go);
  const playing = usePlayer((s) => s.status.state === "playing");
  const toggle = usePlayer((s) => s.toggle);
  const setParams = usePlayer((s) => s.setParams);
  const speed = usePlayer((s) => s.params.speed);
  const locked = usePlayer((s) => !!s.info?.locked);
  const heard = usePlayer(heardSpeed);
  const dur = usePlayer((s) => s.status.duration ?? s.current?.duration ?? 0);
  const pos = useLivePosition(15);
  return (
    <section className="glass mb-8 flex items-center gap-7 rounded-[26px] p-6" aria-label="Continue listening">
      <button className="shrink-0" onClick={() => go({ name: "nowplaying" })} aria-label="Open Now Playing">
        <Artwork src={t.artwork} title={t.album ?? t.title} size={176} rounded="rounded-2xl" className="shadow-2xl" />
      </button>
      <div className="min-w-0 flex-1">
        <div className="flex items-start gap-5">
          <div className="min-w-0 flex-1">
            <h1 className="truncate font-display text-[28px] font-semibold leading-tight tracking-tight" title={t.title}>{t.title}</h1>
            <div className="mt-0.5 truncate text-[14px] text-white/70">{t.artist ?? t.scUser ?? "Unknown artist"}</div>
          </div>
          <button className="grid h-14 w-14 shrink-0 place-items-center rounded-full bg-white text-ink-900 shadow-lg transition-transform hover:scale-105 active:scale-95" aria-label={playing ? "Pause" : "Continue playing"} onClick={toggle}>
            {playing ? <Pause className="h-6 w-6" fill="currentColor" /> : <Play className="ml-1 h-6 w-6" fill="currentColor" />}
          </button>
        </div>
        <div className="mt-3"><WaveSeek trackId={t.id} height={52} /></div>
        <div className="mt-1 flex items-center justify-between text-[12px] tabular-nums text-white/70"><span>{fmtTime(pos / heard)}</span><span>{fmtTime(dur / heard)}</span></div>
        <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
          {SNAPS.map((s) => <button key={s} disabled={locked} aria-pressed={Math.abs(speed - s) < 0.004} className={`chip disabled:opacity-40 ${Math.abs(speed - s) < 0.004 ? "chip-on" : ""}`} onClick={() => setParams({ speed: s })}>{fmtSpeed(s)}</button>)}
          <button className="btn ml-auto h-8" onClick={shuffleAll}><Shuffle className="h-3.5 w-3.5" /> Shuffle library</button>
        </div>
      </div>
    </section>
  );
}

export function HomePage() {
  const [data, setData] = useState<HomeData | null>(null);
  const v = useUi((s) => s.libraryVersion);
  const go = useUi((s) => s.go);
  const current = usePlayer((s) => s.current);
  const play = usePlayer((s) => s.playTracks);
  useEffect(() => { api.home().then(setData).catch(() => {}); }, [v]);
  const hour = new Date().getHours();
  const greet = hour < 5 ? "Late night session" : hour < 12 ? "Good morning" : hour < 18 ? "Good afternoon" : "Good evening";

  if (data && data.stats.tracks === 0 && !data.favourites.length) {
    return (
      <>
        <PageHeader title={greet} />
        <Empty icon={<FolderPlus className="h-7 w-7" />} title="Add your music" body="Choose a folder with MP3, FLAC, WAV, M4A, OGG or Opus files, or get free music to start with."
          action={<div className="flex gap-2"><button className="btn-primary" onClick={pickFolders}>Add a folder</button><button className="btn" onClick={() => go({ name: "getmusic" })}>Get free music</button></div>} />
      </>
    );
  }
  const sp = data?.forSpeed;
  return (
    <>
      {current ? <Continue t={current} /> : (
        <PageHeader title={greet} subtitle={data ? `${count(data.stats.tracks, "song")}, ${fmtLong(data.stats.duration)} of music` : undefined}>
          <button className="btn-primary h-10 px-5" onClick={shuffleAll}><Shuffle className="h-4 w-4" /> Shuffle library</button>
        </PageHeader>
      )}
      {data && (
        <>
          <Shelf title="For you" icon={<Sparkles className="h-5 w-5" />} tracks={data.recommended.map((p) => p.track)} notes={data.recommended.map((p) => p.reason)} />
          {sp && (
            <Shelf title={`Would sound good at ${fmtSpeed(sp.speed)}`} icon={<Gauge className="h-5 w-5" />} tracks={sp.picks.map((p) => p.track)} notes={sp.picks.map((p) => p.reason)}
              onPlay={async (i) => { await play(sp.picks.map((p) => p.track.id), i); usePlayer.getState().setParams({ speed: sp.speed, bypass: false }); }} />
          )}
          <Shelf title="Recently played" icon={<Clock className="h-5 w-5" />} tracks={data.recentlyPlayed} action={<button className="text-[12.5px] text-white/70 hover:text-white" onClick={() => go({ name: "recent" })}>See all</button>} />
          <Shelf title="Just added" icon={<FolderPlus className="h-5 w-5" />} tracks={data.recentlyAdded} />
          <Shelf title="Most played" icon={<TrendingUp className="h-5 w-5" />} tracks={data.mostPlayed} />
          <Shelf title="Favourites" icon={<Heart className="h-5 w-5" />} tracks={data.favourites} />
        </>
      )}
    </>
  );
}
