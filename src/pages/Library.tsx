// Local library, playlists, favourites and history.
import { ArrowDownUp, Clock, FolderPlus, Heart, ListMusic, Loader2, Pin, Play, Plus, RefreshCw, Shuffle, Trash2, Upload, Wand2, X } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useState } from "react";
import { api, on, type Album, type Artist, type Genre, type HistoryEntry, type Playlist, type PlaylistEntry, type ScanProgress, type TrackQuery } from "../lib/api";
import { groupPlays } from "../lib/history";
import { count, EQ_PRESETS, fmtAgo, fmtLong, fmtSpeed, fmtTime, SPEED_PRESETS } from "../lib/format";
import { activeEq } from "../lib/packs";
import { allPacks } from "../lib/applyPack";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { TrackList, usePagedTracks } from "../components/TrackList";
import { Artwork, Empty, PageHeader } from "../components/ui";
import { pickFolders } from "./Home";

export function ScanBanner() {
  const [p, setP] = useState<ScanProgress | null>(null);
  useEffect(() => {
    const u = on<ScanProgress>("scan-progress", (x) => {
      setP(x);
      if (x.done) {
        useUi.getState().bumpLibrary();
        if (x.phase === "done" && (x.added || x.updated)) toast(`Library updated: ${x.added} added, ${x.updated} updated${x.failed ? `, ${x.failed} unreadable` : ""}`, "success", 4000);
        setTimeout(() => setP(null), 2500);
      } else if (x.processed % 600 === 0) useUi.getState().bumpLibrary();
    });
    return () => { u.then((f) => f()); };
  }, []);
  if (!p) return null;
  const pct = p.found ? Math.round((p.processed / p.found) * 100) : 0;
  return (
    <div className="glass mb-5 flex items-center gap-4 rounded-2xl px-4 py-3">
      {p.done ? <RefreshCw className="h-4 w-4 text-emerald-400" /> : <Loader2 className="h-4 w-4 animate-spin text-accent2" />}
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium">
          {p.phase === "discovering" ? `Finding music… ${p.found.toLocaleString()} files` : p.done ? `Scan ${p.phase}` : `Indexing ${p.processed.toLocaleString()} / ${p.found.toLocaleString()}`}
          <span className="ml-2 text-white/65">{p.added} new · {p.updated} updated · {p.skipped} unchanged{p.failed ? ` · ${p.failed} failed` : ""}</span>
        </div>
        <div className="mt-1.5 h-1 overflow-hidden rounded-full bg-white/[0.08]"><div className="h-full bg-gradient-to-r from-accent to-accent2 transition-all" style={{ width: `${p.done ? 100 : pct}%` }} /></div>
      </div>
      {!p.done && <button className="chip" onClick={() => api.cancelScan()}>Cancel</button>}
    </div>
  );
}

const DURATIONS: { label: string; min?: number; max?: number }[] = [
  { label: "Any length" }, { label: "< 3 min", max: 180 }, { label: "3–6 min", min: 180, max: 360 }, { label: "> 6 min", min: 360 },
];

export function LibraryPage() {
  const route = useUi((s) => s.route);
  const r = route.name === "library" ? route : { name: "library" as const };
  const tab = r.tab ?? "tracks";
  const go = useUi((s) => s.go);
  const search = useUi((s) => s.search);
  const v = useUi((s) => s.libraryVersion);
  const [sort, setSort] = useState<{ key: string; desc: boolean }>({ key: "artist", desc: false });
  const [dur, setDur] = useState(0);
  const [artists, setArtists] = useState<Artist[]>([]);
  const [albums, setAlbums] = useState<Album[]>([]);
  const [genres, setGenres] = useState<Genre[]>([]);
  const [debounced, setDebounced] = useState(search);
  useEffect(() => { const t = setTimeout(() => setDebounced(search), 120); return () => clearTimeout(t); }, [search]);
  useEffect(() => {
    if (tab === "artists") api.artists().then(setArtists);
    if (tab === "albums") api.albums().then(setAlbums);
    api.genres().then(setGenres);
  }, [tab, v]);

  const query: TrackQuery = useMemo(() => ({
    search: debounced || undefined, artistId: r.artistId, albumId: r.albumId, genre: r.genre,
    minDuration: DURATIONS[dur].min, maxDuration: DURATIONS[dur].max, sort: sort.key as TrackQuery["sort"], desc: sort.desc,
  }), [debounced, r.artistId, r.albumId, r.genre, dur, sort]);

  const paged = usePagedTracks((offset, limit) => api.tracks({ ...query, offset, limit }), [JSON.stringify(query), v]);
  const play = usePlayer((s) => s.playTracks);
  const playIndex = useCallback(async (i: number) => { const ids = await api.trackIds(query); play(ids, i); }, [query, play]);

  const filterLabel = r.artistId ? artists.find((a) => a.id === r.artistId)?.name ?? paged.getRow(0)?.artist ?? "Artist" : r.albumId ? paged.getRow(0)?.album ?? "Album" : r.genre;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ScanBanner />
      <PageHeader title="Songs" subtitle={`${count(paged.total, "song")}${debounced ? ` matching “${debounced}”` : ""}`}>
        <button className="btn" onClick={async () => { const s = await open({ multiple: true, filters: [{ name: "Audio", extensions: ["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "aiff", "alac"] }] }); const files = Array.isArray(s) ? s : s ? [s] : []; if (files.length) api.importFiles(files as string[]); }}>
          <Upload className="h-4 w-4" /> Import files
        </button>
        <button className="btn" onClick={pickFolders}><FolderPlus className="h-4 w-4" /> Add folder</button>
        <button className="btn-primary" disabled={!paged.total} onClick={() => playIndex(0)}><Play className="h-4 w-4" fill="currentColor" /> Play all</button>
      </PageHeader>

      <div className="mb-4 flex flex-wrap items-center gap-2">
        {(["tracks", "artists", "albums", "genres"] as const).map((t) => (
          <button key={t} className={`chip capitalize ${tab === t && !r.artistId && !r.albumId && !r.genre ? "chip-on" : ""}`} onClick={() => go({ name: "library", tab: t })}>{t}</button>
        ))}
        {filterLabel && (
          <span className="chip chip-on">{filterLabel}<button aria-label="Clear filter" onClick={() => go({ name: "library", tab: "tracks" })}><X className="h-3 w-3" /></button></span>
        )}
        <div className="mx-1 h-5 w-px bg-white/10" />
        {tab === "tracks" && (
          <>
            <select className="input h-7 w-auto rounded-full px-3 text-[12px]" value={dur} onChange={(e) => setDur(+e.target.value)} aria-label="Filter by duration">
              {DURATIONS.map((d, i) => <option key={d.label} value={i}>{d.label}</option>)}
            </select>
            <select className="input h-7 w-auto rounded-full px-3 text-[12px]" value={r.genre ?? ""} onChange={(e) => go({ name: "library", tab: "tracks", artistId: r.artistId, genre: e.target.value || undefined })} aria-label="Filter by genre">
              <option value="">All genres</option>
              {genres.map((g) => <option key={g.genre} value={g.genre}>{g.genre} ({g.count})</option>)}
            </select>
            <select className="input h-7 w-auto rounded-full px-3 text-[12px]" value={sort.key} onChange={(e) => setSort({ key: e.target.value, desc: ["added", "plays", "recent"].includes(e.target.value) })} aria-label="Sort">
              {[["artist", "Artist"], ["title", "Title"], ["album", "Album"], ["added", "Recently added"], ["plays", "Most played"], ["recent", "Recently played"], ["duration", "Duration"], ["genre", "Genre"]].map(([k, l]) => <option key={k} value={k}>Sort: {l}</option>)}
            </select>
            <button className="chip" onClick={() => setSort((s) => ({ ...s, desc: !s.desc }))} aria-label="Reverse sort"><ArrowDownUp className="h-3 w-3" /></button>
          </>
        )}
      </div>

      {tab === "artists" && !r.artistId ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-3 overflow-y-auto pb-6">
          {artists.filter((a) => !debounced || a.name.toLowerCase().includes(debounced.toLowerCase())).map((a) => (
            <button key={a.id} onClick={() => go({ name: "library", tab: "tracks", artistId: a.id })} className="rounded-2xl p-3 text-center transition hover:bg-white/[0.05]">
              <Artwork src={a.artwork} title={a.name} size="100%" rounded="rounded-full" className="mx-auto aspect-square" />
              <div className="mt-2 truncate text-[13px] font-semibold">{a.name}</div>
              <div className="text-[11.5px] text-white/65">{count(a.trackCount, "song")}</div>
            </button>
          ))}
        </div>
      ) : tab === "albums" && !r.albumId ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(160px,1fr))] gap-3 overflow-y-auto pb-6">
          {albums.filter((a) => !debounced || `${a.title} ${a.artist}`.toLowerCase().includes(debounced.toLowerCase())).map((a) => (
            <button key={a.id} onClick={() => go({ name: "library", tab: "tracks", albumId: a.id })} className="rounded-2xl p-2.5 text-left transition hover:bg-white/[0.05]">
              <Artwork src={a.artwork} title={a.title} size="100%" rounded="rounded-xl" className="aspect-square shadow-lg" />
              <div className="mt-2 truncate text-[13px] font-semibold">{a.title}</div>
              <div className="truncate text-[11.5px] text-white/65">{a.artist ?? "Various"}{a.year ? ` · ${a.year}` : ""}</div>
            </button>
          ))}
        </div>
      ) : tab === "genres" && !r.genre ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(190px,1fr))] gap-3 overflow-y-auto pb-6">
          {genres.map((g, i) => (
            <button key={g.genre} onClick={() => go({ name: "library", tab: "tracks", genre: g.genre })} className="h-24 rounded-2xl p-4 text-left transition hover:scale-[1.02]"
              style={{ background: `linear-gradient(135deg, hsl(${(i * 47 + 250) % 360} 65% 42% / 0.6), hsl(${(i * 47 + 300) % 360} 70% 28% / 0.4))` }}>
              <div className="font-display text-[16px] font-semibold">{g.genre}</div>
              <div className="text-[12px] text-white/60">{count(g.count, "song")}</div>
            </button>
          ))}
        </div>
      ) : paged.total === 0 && !paged.loading ? (
        <Empty icon={<FolderPlus className="h-7 w-7" />} title={debounced ? "No matches" : "No tracks yet"} body={debounced ? "Try a shorter search — matching works on the start of words in titles, artists, albums and genres." : "Add a folder to start indexing your music."} action={!debounced && <button className="btn-primary" onClick={pickFolders}>Add a folder</button>} />
      ) : (
        <TrackList
          count={paged.total}
          getRow={paged.getRow}
          onNeedRange={paged.needRange}
          onPlay={playIndex}
          getAllIds={() => api.trackIds(query)}
          sort={sort}
          onSort={(k) => setSort((s) => ({ key: k, desc: s.key === k ? !s.desc : false }))}
          showAdded={sort.key === "added"}
          extraMenu={(_t, _i, ids) => [{
            label: ids.length > 1 ? `Remove ${ids.length} from library` : "Remove from library", icon: <Trash2 className="h-4 w-4" />, danger: true,
            onClick: async () => { await api.removeTracks(ids); useUi.getState().bumpLibrary(); toast("Removed from library (files were not deleted)", "info"); },
          }]}
        />
      )}
    </div>
  );
}

export function PlaylistsPage() {
  const [lists, setLists] = useState<Playlist[]>([]);
  const v = useUi((s) => s.libraryVersion);
  const go = useUi((s) => s.go);
  useEffect(() => { api.playlists().then(setLists); }, [v]);
  return (
    <>
      <PageHeader title="Playlists" subtitle={lists.length ? count(lists.length, "playlist") : undefined}>
        <button className="btn" onClick={() => useUi.setState({ dialog: { kind: "smartPlaylist" } })}><Wand2 className="h-4 w-4" /> New smart playlist</button>
        <button className="btn-primary" onClick={() => useUi.setState({ dialog: { kind: "newPlaylist" } })}><Plus className="h-4 w-4" /> New playlist</button>
      </PageHeader>
      {lists.length ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(190px,1fr))] gap-3">
          {lists.map((p) => (
            <button key={p.id} onClick={() => go({ name: "playlist", id: p.id })} className="group rounded-2xl p-3 text-left transition hover:bg-white/[0.05]">
              <Mosaic arts={p.artworks} title={p.name} />
              <div className="mt-2.5 flex items-center gap-1.5 truncate font-semibold">{p.pinned && <Pin className="h-3 w-3 text-accent2" />}{p.name}</div>
              <div className="text-[12px] text-white/65">{count(p.trackCount, "song")} · {fmtLong(p.duration)}</div>
            </button>
          ))}
        </div>
      ) : (
        <Empty icon={<ListMusic className="h-7 w-7" />} title="No playlists yet" body="Playlists can mix local files and SoundCloud tracks." action={<button className="btn-primary" onClick={() => useUi.setState({ dialog: { kind: "newPlaylist" } })}>Create one</button>} />
      )}
    </>
  );
}

function Mosaic({ arts, title, size = "100%" }: { arts: string[]; title: string; size?: string | number }) {
  if (arts.length < 4) return <Artwork src={arts[0]} title={title} size={size} rounded="rounded-2xl" className="aspect-square shadow-lg" />;
  return (
    <div className="grid aspect-square grid-cols-2 overflow-hidden rounded-2xl shadow-lg" style={{ width: size }}>
      {arts.slice(0, 4).map((a, i) => <Artwork key={i} src={a} title={title} size="100%" rounded="" className="aspect-square" />)}
    </div>
  );
}

export function PlaylistPage({ id }: { id: number }) {
  const [entries, setEntries] = useState<PlaylistEntry[]>([]);
  const [meta, setMeta] = useState<Playlist | null>(null);
  const [renaming, setRenaming] = useState(false);
  const [name, setName] = useState("");
  const v = useUi((s) => s.libraryVersion);
  const play = usePlayer((s) => s.playTracks);
  const reload = useCallback(() => {
    api.playlistTracks(id).then(setEntries);
    api.playlists().then((ls) => { const m = ls.find((x) => x.id === id) ?? null; setMeta(m); setName(m?.name ?? ""); });
  }, [id]);
  useEffect(reload, [reload, v]);
  const ids = entries.map((e) => e.track.id);
  const total = entries.reduce((a, e) => a + e.track.duration, 0);
  if (!meta) return null;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="mb-6 flex items-end gap-6">
        <div className="w-[180px] shrink-0"><Mosaic arts={meta.artworks} title={meta.name} /></div>
        <div className="min-w-0 flex-1">
          <div className="label">Playlist</div>
          {renaming ? (
            <input autoFocus className="input mt-1 h-12 font-display text-[26px] font-semibold" value={name} onChange={(e) => setName(e.target.value)}
              onBlur={async () => { setRenaming(false); if (name.trim() && name !== meta.name) { await api.updatePlaylist(id, { name }); useUi.getState().bumpLibrary(); } }}
              onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()} />
          ) : (
            <h1 className="cursor-text font-display text-[34px] font-semibold leading-tight tracking-tight" onDoubleClick={() => setRenaming(true)} title="Double-click to rename">{meta.name}</h1>
          )}
          {meta.description && <p className="mt-1 text-[13px] text-white/[0.72]">{meta.description}</p>}
          <div className="mt-1 text-[12.5px] text-white/65">{meta.rules && <span className="mr-2 rounded-md bg-accent/20 px-1.5 py-px text-[11.5px] font-semibold uppercase text-accent2">Smart · updates itself</span>}{count(entries.length, "song")} · {fmtLong(total)}</div>
          <div className="mt-4 flex flex-wrap gap-2">
            <button className="btn-primary" disabled={!ids.length} onClick={() => play(ids, 0, 0, { playlistId: id })}><Play className="h-4 w-4" fill="currentColor" /> Play</button>
            <button className="btn" disabled={!ids.length} onClick={() => { const p = usePlayer.getState(); if (!p.shuffle) p.toggleShuffle(); play(ids, Math.floor(Math.random() * ids.length), 0, { playlistId: id }); }}><Shuffle className="h-4 w-4" /> Shuffle</button>
            {meta.rules && <button className="btn" onClick={() => useUi.setState({ dialog: { kind: "smartPlaylist", id, name: meta.name, rules: meta.rules! } })}><Wand2 className="h-4 w-4" /> Edit rules</button>}
            {!meta.rules && <select className="input h-9 w-auto rounded-xl text-[12.5px]" value="" onChange={async (e) => { if (!e.target.value) return; const [by, d] = e.target.value.split(":"); await api.sortPlaylist(id, by, d === "desc"); reload(); }} aria-label="Sort playlist">
              <option value="">Sort playlist…</option>
              <option value="title:asc">Title A–Z</option><option value="artist:asc">Artist A–Z</option><option value="album:asc">Album</option>
              <option value="duration:asc">Shortest first</option><option value="duration:desc">Longest first</option>
              <option value="added:desc">Recently added</option><option value="plays:desc">Most played</option>
            </select>}
            <button className="btn" onClick={async () => { await api.updatePlaylist(id, { pinned: !meta.pinned }); useUi.getState().bumpLibrary(); }}><Pin className="h-4 w-4" /> {meta.pinned ? "Unpin" : "Pin"}</button>
            <button className="btn hover:!bg-rose-500/20" onClick={async () => { await api.deletePlaylist(id); useUi.getState().bumpLibrary(); useUi.getState().go({ name: "playlists" }); toast(`Deleted “${meta.name}”`); }}><Trash2 className="h-4 w-4" /> Delete</button>
          </div>
          <PlaylistSound playlistId={id} />
        </div>
      </div>
      {entries.length ? (
        <TrackList
          count={entries.length}
          getRow={(i) => entries[i]?.track}
          onPlay={(i) => play(ids, i, 0, { playlistId: id })}
          getAllIds={async () => ids}
          extraMenu={(t, i) => meta.rules ? [] : [
            { label: "Move up", disabled: i === 0, onClick: async () => { await api.movePlaylistEntry(id, i, i - 1); reload(); } },
            { label: "Move down", disabled: i === entries.length - 1, onClick: async () => { await api.movePlaylistEntry(id, i, i + 1); reload(); } },
            { label: "Remove from playlist", icon: <Trash2 className="h-4 w-4" />, danger: true, onClick: async () => { await api.removeFromPlaylist(id, [entries[i].entryId]); reload(); useUi.getState().bumpLibrary(); toast(`Removed “${t.title}”`); } },
          ]}
        />
      ) : (
        <Empty icon={<ListMusic className="h-7 w-7" />} title="This playlist is empty" body="Right-click tracks in your library or on SoundCloud and choose “Add to playlist…”." />
      )}
    </div>
  );
}

export function FavouritesPage() {
  const v = useUi((s) => s.libraryVersion);
  const q: TrackQuery = { favouritesOnly: true, source: undefined, sort: "added", desc: true };
  const paged = usePagedTracks((offset, limit) => api.tracks({ ...q, offset, limit }), [v]);
  const play = usePlayer((s) => s.playTracks);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader title="Favourites" subtitle={paged.total ? `${count(paged.total, "song")} you love` : undefined}>
        <button className="btn-primary" disabled={!paged.total} onClick={async () => play(await api.trackIds(q), 0)}><Play className="h-4 w-4" fill="currentColor" /> Play all</button>
      </PageHeader>
      {paged.total ? (
        <TrackList count={paged.total} getRow={paged.getRow} onNeedRange={paged.needRange} onPlay={async (i) => play(await api.trackIds(q), i)} getAllIds={() => api.trackIds(q)} showAdded />
      ) : !paged.loading && <Empty icon={<Heart className="h-7 w-7" />} title="No favourites yet" body="Tap the heart on any track — local or SoundCloud — to keep it here." />}
    </div>
  );
}

export function RecentPage() {
  const [hist, setHist] = useState<HistoryEntry[]>([]);
  const v = useUi((s) => s.libraryVersion);
  const play = usePlayer((s) => s.playTracks);
  const cur = usePlayer((s) => s.current?.id);
  useEffect(() => { api.history(1000).then(setHist); }, [v, cur]);
  const groups = useMemo(() => {
    const m = new Map<string, HistoryEntry[]>();
    for (const h of hist) {
      const d = new Date(h.playedAt * 1000);
      const today = new Date();
      const key = d.toDateString() === today.toDateString() ? "Today" : d.toDateString() === new Date(Date.now() - 864e5).toDateString() ? "Yesterday" : d.toLocaleDateString(undefined, { weekday: "long", month: "short", day: "numeric" });
      m.set(key, [...(m.get(key) ?? []), h]);
    }
    return [...m.entries()];
  }, [hist]);
  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="History" subtitle="What you played, and at which speed.">
        <button className="btn" disabled={!hist.length} onClick={async () => { await api.clearHistory(); setHist([]); toast("History cleared"); }}><Trash2 className="h-4 w-4" /> Clear history</button>
      </PageHeader>
      {!hist.length && <Empty icon={<Clock className="h-7 w-7" />} title="No history yet" body="Tracks appear here after you've listened for 30 seconds (or half of a short track)." />}
      {groups.map(([day, items]) => (
        <section key={day} className="mb-6">
          <h2 className="label mb-2 px-2 text-[12px]">{day}</h2>
          {groupPlays(items).map((h) => (
            <button key={h.key} onClick={() => play([h.track.id])} className="group flex w-full items-center gap-3 rounded-xl px-2 py-2 text-left hover:bg-white/[0.045]">
              <Artwork src={h.track.artwork} title={h.track.title} size={40} rounded="rounded-md" />
              <div className="min-w-0 flex-1"><div className="truncate text-[13px] font-medium">{h.track.title}{h.plays > 1 && <span className="ml-2 tabular-nums text-accent2" title={`${h.plays} times in a row`}>×{h.plays}</span>}</div><div className="truncate text-[12px] text-white/65">{h.track.artist ?? h.track.scUser ?? "Unknown artist"}</div></div>
              <span className={`rounded-full px-2 py-0.5 text-[11.5px] tabular-nums ${h.speed !== 1 ? "bg-accent/15 text-accent2" : "text-white/60"}`}>{fmtSpeed(h.speed)}</span>
              <span className="w-16 text-right text-[12px] tabular-nums text-white/60">{fmtTime(h.seconds)}</span>
              <span className="w-24 text-right text-[12px] text-white/60">{fmtAgo(h.playedAt)}</span>
            </button>
          ))}
        </section>
      ))}
    </div>
  );
}

/** Link an Audio Pack, speed and equalizer to this playlist: they apply whenever it plays. */
function PlaylistSound({ playlistId }: { playlistId: number }) {
  const { settings, setSetting } = useUi();
  const linked = settings.playlistPacks[String(playlistId)] ?? "";
  const set = (packId: string) => {
    const next = { ...settings.playlistPacks };
    if (packId) next[String(playlistId)] = packId;
    else delete next[String(playlistId)];
    setSetting("playlistPacks", next);
  };
  const tweak = settings.playlistTweaks[String(playlistId)] ?? {};
  const setTweak = (t: typeof tweak) => {
    const { [String(playlistId)]: _, ...rest } = settings.playlistTweaks;
    setSetting("playlistTweaks", t.eq != null || t.speed != null ? { ...rest, [String(playlistId)]: t } : rest);
  };
  const pickEq = (v: string) => {
    if (v === "saved") return;
    if (v !== "current") return setTweak({ ...tweak, eq: v || undefined });
    const eq = activeEq(usePlayer.getState().params);
    if (eq) setTweak({ ...tweak, eq });
    else toast("Turn on the graphic equalizer and shape it first, then save it here.", "info", 4000);
  };
  const cls = "input h-9 w-auto rounded-xl text-[12.5px]";
  return (<div className="mt-2 flex flex-wrap gap-2">
    <select className="input h-9 w-auto rounded-xl text-[12.5px]" value={linked} onChange={(e) => set(e.target.value)} aria-label="Playlist sound" title="Audio Pack used whenever this playlist plays">
      <option value="">Sound: your current settings</option>
      {allPacks().map((p) => <option key={p.id} value={p.id}>Sound: {p.name}</option>)}
    </select>
    <select className={cls} value={tweak.speed ?? ""} onChange={(e) => setTweak({ ...tweak, speed: e.target.value ? Number(e.target.value) : undefined })} aria-label="Playlist speed" title="Speed used whenever this playlist plays">
      <option value="">Speed: {linked ? "from the pack" : "current"}</option>
      {SPEED_PRESETS.map((s) => <option key={s} value={s}>Speed: {fmtSpeed(s)}</option>)}
    </select>
    <select className={cls} value={Array.isArray(tweak.eq) ? "saved" : tweak.eq ?? ""} onChange={(e) => pickEq(e.target.value)} aria-label="Playlist equalizer" title="Equalizer used whenever this playlist plays">
      <option value="">EQ: current</option>
      {Object.keys(EQ_PRESETS).map((n) => <option key={n} value={n}>EQ: {n}</option>)}
      {Array.isArray(tweak.eq) && <option value="saved">EQ: saved for this playlist</option>}
      <option value="current">Save my equalizer as it is now</option>
    </select>
  </div>);
}
