// Spotify mode: connect your own Premium account, browse it and play it through Spotify.
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowLeft, Copy, ExternalLink, Laptop, ListChecks, Loader2, Pause, Play, Repeat, Repeat1, Search, Shuffle, SkipBack, SkipForward, Speaker, Volume2 } from "lucide-react";
import { useEffect, useState } from "react";
import { fmtTime } from "../lib/format";
import { mapList, mapTracks, spotify, spotifyPosition, useSpotify, type SpDevice, type SpList, type SpTrack } from "../store/spotify";
import { toast } from "../store/ui";
import { Artwork, Empty, PageHeader, Slider } from "../components/ui";
import { SpotifyCheck } from "../components/SpotifyCheck";

const err = (e: unknown) => toast(String((e as Error)?.message ?? e), "error", 7000);

/** Spotify asks for a clear credit and a link back wherever its content is shown. */
function OnSpotify({ url, label = "Open in Spotify" }: { url: string; label?: string }) {
  return <button className="inline-flex items-center gap-1 text-[11.5px] text-white/70 hover:text-white" onClick={(e) => { e.stopPropagation(); openUrl(url); }}>{label} <ExternalLink className="h-3 w-3" /></button>;
}

function Setup() {
  const { status, setClientId, connect } = useSpotify();
  const [id, setId] = useState(status?.clientId ?? "");
  const [busy, setBusy] = useState(false);
  const uri = status?.redirectUri ?? "";
  const go = async () => {
    setBusy(true);
    try { await setClientId(id); await connect(); toast("Spotify connected", "success"); } catch (e) { err(e); } finally { setBusy(false); }
  };
  const step = "flex gap-3 text-[13px] leading-relaxed text-white/70 before:grid before:h-6 before:w-6 before:shrink-0 before:place-items-center before:rounded-full before:bg-white/10 before:text-[12px] before:font-semibold before:text-white before:content-[counter(s)] [counter-increment:s]";
  return (
    <div className="glass max-w-2xl rounded-3xl p-6">
      <h2 className="section-title">Connect your Spotify</h2>
      <p className="mt-1 text-[12.5px] text-white/70">Needs Spotify Premium. Spotify gives each person their own free key for this, so there's a one-time setup of about two minutes.</p>
      <ol className="mt-5 space-y-4 [counter-reset:s]">
        <li className={step}><span>Open <button className="text-accent2 underline" onClick={() => openUrl("https://developer.spotify.com/dashboard")}>Spotify's developer dashboard</button>, sign in and choose <b>Create app</b>. Any name works.</span></li>
        <li className={step}><span>As <b>Redirect URI</b> use <code className="select-text rounded bg-black/40 px-1.5 py-0.5">{uri}</code> <button className="icon-btn inline-flex h-6 w-6" aria-label="Copy redirect address" onClick={() => navigator.clipboard.writeText(uri).then(() => toast("Copied", "success"))}><Copy className="h-3 w-3" /></button><br />and tick <b>Web API</b> and <b>Web Playback SDK</b>.</span></li>
        <li className={step}><span>Copy the app's <b>Client ID</b> here. You don't need the secret.</span></li>
      </ol>
      <form className="mt-5 flex gap-2" onSubmit={(e) => { e.preventDefault(); go(); }}>
        <input className="input font-mono" placeholder="Client ID" aria-label="Spotify Client ID" value={id} onChange={(e) => setId(e.target.value)} spellCheck={false} />
        <button className="btn-primary h-10 shrink-0" disabled={busy || !id.trim()}>{busy ? <><Loader2 className="h-4 w-4 animate-spin" /> Waiting for your browser…</> : "Connect"}</button>
      </form>
      <p className="mt-4 text-[12px] text-white/65">You sign in on Spotify's own page. HumbleBountyHunter never sees your password. Spotify's songs play as they are: speed, pitch and effects work on your own files only.</p>
    </div>
  );
}

function Rows({ tracks, context }: { tracks: SpTrack[]; context?: string }) {
  const play = useSpotify((s) => s.play);
  const now = useSpotify((s) => (s.active ? s.playback.track?.uri : undefined));
  return (
    <div>
      {tracks.map((t, i) => {
        const start = () => play(context ? { context, at: t.uri } : { uris: tracks.slice(i, i + 100).map((x) => x.uri) });
        return (
          <div key={`${t.uri}-${i}`} onDoubleClick={start} className={`group grid grid-cols-[40px_minmax(0,1.4fr)_minmax(0,1fr)_auto_52px] items-center gap-3 rounded-xl px-2 py-1.5 hover:bg-white/[0.04] ${now === t.uri ? "bg-accent/10" : ""}`}>
            <button className="relative" aria-label={`Play ${t.name}`} onClick={start}>
              <Artwork src={t.image} title={t.name} size={40} rounded="rounded" />
              <span className="absolute inset-0 grid place-items-center rounded bg-black/50 opacity-0 transition group-hover:opacity-100"><Play className="h-4 w-4" fill="currentColor" /></span>
            </button>
            <div className="min-w-0"><div className={`truncate text-[13.5px] font-medium ${now === t.uri ? "text-accent2" : ""}`}>{t.name}</div><div className="truncate text-[12px] text-white/70">{t.artists}</div></div>
            <div className="truncate text-[12px] text-white/65">{t.album}</div>
            <span className="opacity-0 transition focus-within:opacity-100 group-hover:opacity-100"><OnSpotify url={t.url} /></span>
            <div className="text-right text-[12px] tabular-nums text-white/65">{fmtTime(t.durationMs / 1000)}</div>
          </div>
        );
      })}
    </div>
  );
}

function Grid({ lists, open }: { lists: SpList[]; open: (l: SpList) => void }) {
  const play = useSpotify((s) => s.play);
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4">
      {lists.map((l) => (
        <div key={l.uri} className="group">
          <div className="relative">
            <button className="block w-full" aria-label={`Open ${l.name}`} onClick={() => open(l)}><Artwork src={l.image} title={l.name} size="100%" rounded="rounded-lg" className="aspect-square" /></button>
            <button aria-label={`Play ${l.name}`} onClick={() => play({ context: l.uri })} className="absolute bottom-2 right-2 play-btn h-10 w-10 opacity-0 !transition-opacity focus-visible:opacity-100 group-hover:opacity-100"><Play className="ml-0.5 h-4 w-4" fill="currentColor" /></button>
          </div>
          <div className="mt-2 truncate text-[13px] font-semibold">{l.name}</div>
          <div className="truncate text-[12px] text-white/65">{[l.by, l.count != null && `${l.count} songs`].filter(Boolean).join(" · ")}</div>
        </div>
      ))}
    </div>
  );
}

type Tab = "playlists" | "liked" | "albums" | "search";
/** Songs of a list, in Spotify's own paths. */
const songsOf = (l: SpList | null) => (!l ? "/me/tracks" : l.kind === "album" ? `/albums/${l.id}/tracks` : `/playlists/${l.id}/items`);
const PAGE: Record<Tab, number> = { playlists: 50, liked: 50, albums: 50, search: 10 };

function Browser() {
  const [tab, setTab] = useState<Tab>("playlists");
  const [open, setOpen] = useState<SpList | null>(null);
  const [q, setQ] = useState("");
  const [term, setTerm] = useState("");
  const [tracks, setTracks] = useState<SpTrack[]>([]);
  const [lists, setLists] = useState<SpList[]>([]);
  const [offset, setOffset] = useState(0);
  const [more, setMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => { const id = window.setTimeout(() => setTerm(q.trim()), 350); return () => window.clearTimeout(id); }, [q]);
  const key = `${tab}|${open?.uri ?? ""}|${tab === "search" ? term : ""}`;
  const [loadedKey, setLoadedKey] = useState("");
  useEffect(() => {
    let live = true;
    const first = loadedKey !== key;
    const at = first ? 0 : offset;
    if (first) { setTracks([]); setLists([]); setNote(null); }
    if (tab === "search" && !open && !term) { setMore(false); setLoadedKey(key); return; }
    const limit = open ? 50 : PAGE[tab];
    const path = open
      ? `/${open.kind}s/${open.id}/${open.kind === "album" ? "tracks" : "items"}?limit=${limit}&offset=${at}`
      : tab === "playlists" ? `/me/playlists?limit=${limit}&offset=${at}`
      : tab === "liked" ? `/me/tracks?limit=${limit}&offset=${at}`
      : tab === "albums" ? `/me/albums?limit=${limit}&offset=${at}`
      : `/search?type=track,album&limit=${limit}&offset=${at}&q=${encodeURIComponent(term)}`;
    setLoading(true);
    spotify("GET", path).then((r) => {
      if (!live) return;
      const page = tab === "search" && !open ? r.tracks : r;
      let t: SpTrack[] = [], l: SpList[] = [];
      if (open || tab === "liked") t = mapTracks(page.items).map((x) => (open?.kind === "album" ? { ...x, album: open.name, image: open.image } : x));
      else if (tab === "search") { t = mapTracks(r.tracks?.items); l = at ? [] : (r.albums?.items ?? []).map((a: unknown) => mapList(a, "album")).filter(Boolean); }
      else l = page.items.map((x: { album?: unknown }) => (tab === "albums" ? mapList(x.album, "album") : mapList(x, "playlist"))).filter(Boolean);
      setTracks((p) => (first ? t : [...p, ...t]));
      setLists((p) => (first ? l : [...p, ...l]));
      setMore(!!page?.next);
      setOffset(at);
    }).catch((e) => {
      if (!live) return;
      // Spotify only lists the songs of playlists you own or share. Others still play.
      if (open?.kind === "playlist") setNote("Spotify doesn't let apps list this playlist's songs, but you can still play it.");
      else { setNote(String(e)); }
      setMore(false);
    }).finally(() => { if (live) { setLoading(false); setLoadedKey(key); } });
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, offset]);
  const [check, setCheck] = useState(false);
  useEffect(() => setCheck(false), [tab, open?.uri]);
  const canCheck = tab === "liked" || open != null;
  const reset = (f: () => void) => { setOffset(0); f(); };
  const play = useSpotify((s) => s.play);

  return (
    <>
      {open ? (
        <div className="mb-5 flex items-end gap-5">
          <Artwork src={open.image} title={open.name} size={128} rounded="rounded-lg" />
          <div className="min-w-0">
            <button className="mb-2 inline-flex items-center gap-1 text-[12.5px] text-white/70 hover:text-white" onClick={() => reset(() => setOpen(null))}><ArrowLeft className="h-3.5 w-3.5" /> Back</button>
            <h2 className="truncate font-display text-[26px] font-semibold">{open.name}</h2>
            <p className="text-[12.5px] text-white/70">{open.by}</p>
            <div className="mt-3 flex items-center gap-3"><button className="btn-primary" onClick={() => play({ context: open.uri })}><Play className="h-4 w-4" fill="currentColor" /> Play</button><button className={`btn ${check ? "icon-on" : ""}`} aria-pressed={check} onClick={() => setCheck((c) => !c)}><ListChecks className="h-4 w-4" /> Do I have these?</button><OnSpotify url={open.url} /></div>
          </div>
        </div>
      ) : (
        <div className="mb-5 flex flex-wrap items-center gap-2">
          {(["playlists", "liked", "albums", "search"] as Tab[]).map((t) => <button key={t} className={`chip h-8 ${tab === t ? "chip-on" : ""}`} onClick={() => reset(() => setTab(t))}>{{ playlists: "Playlists", liked: "Liked songs", albums: "Albums", search: "Search" }[t]}</button>)}
          {tab === "liked" && <button className={`btn ml-auto h-8 ${check ? "icon-on" : ""}`} aria-pressed={check} onClick={() => setCheck((c) => !c)}><ListChecks className="h-4 w-4" /> Do I have these?</button>}
          {tab === "search" && <div className="relative min-w-[240px] flex-1"><Search className="pointer-events-none absolute left-3 top-2.5 h-4 w-4 text-white/60" /><input autoFocus className="input h-9 pl-9" placeholder="Search Spotify" aria-label="Search Spotify" value={q} onChange={(e) => { setOffset(0); setQ(e.target.value); }} /></div>}
        </div>
      )}
      {check && canCheck ? <SpotifyCheck path={songsOf(open)} name={open?.name ?? "Liked songs"} /> : <>
      {note && <p className="mb-4 text-[13px] text-white/60" role="status">{note}</p>}
      {tab === "search" && !open && !term && <Empty icon={<Search className="h-6 w-6" />} title="Search Spotify's songs and albums" />}
      {lists.length > 0 && !open && <div className="mb-6"><Grid lists={lists} open={(l) => reset(() => setOpen(l))} /></div>}
      {tracks.length > 0 && <Rows tracks={tracks} context={open?.uri} />}
      {loading && <div className="grid place-items-center py-8"><Loader2 className="h-5 w-5 animate-spin text-white/65" /></div>}
      {!loading && !note && !lists.length && !tracks.length && loadedKey === key && (tab !== "search" || term) && <Empty icon={<Search className="h-6 w-6" />} title="Nothing here yet" />}
      {more && !loading && <div className="flex justify-center py-4"><button className="btn" onClick={() => setOffset((o) => o + (open ? 50 : PAGE[tab]))}>Show more</button></div>}
      </>}
    </>
  );
}

export function SpotifyPage() {
  const { status, load, disconnect } = useSpotify();
  useEffect(() => { load().catch(err); }, [load]);
  if (!status) return null;
  return (
    <>
      <PageHeader title="Spotify" subtitle={status.signedIn ? "Your account. Music, covers and details come from Spotify." : "Play your own Premium account here"}>
        {status.signedIn && <button className="btn" onClick={() => disconnect().catch(err)}>Disconnect</button>}
      </PageHeader>
      <div className="-mx-2 min-h-0 flex-1 overflow-y-auto px-2">{status.signedIn ? <Browser /> : <Setup />}</div>
    </>
  );
}

function Devices() {
  const [list, setList] = useState<SpDevice[] | null>(null);
  const { device, here, deviceName, useDevice } = useSpotify();
  const toggle = () => { if (list) { setList(null); return; } setList([]); spotify("GET", "/me/player/devices").then((r) => setList(r.devices.filter((d: SpDevice) => d.id && d.id !== here))).catch(err); };
  const row = (d: SpDevice, on: boolean) => <button key={d.id} className={`flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-[13px] hover:bg-white/[0.07] ${on ? "text-accent2" : ""}`} onClick={() => { setList(null); useDevice(d); }}>{d.id === "here" || d.type === "Computer" ? <Laptop className="h-4 w-4" /> : <Speaker className="h-4 w-4" />} {d.name}</button>;
  return (
    <div className="relative">
      <button className="icon-btn" aria-label="Choose a Spotify device" aria-expanded={!!list} title={deviceName ? `Playing on ${deviceName}` : "Devices"} onClick={toggle}><Speaker className="h-4 w-4" /></button>
      {list && <div className="glass-strong absolute bottom-12 right-0 z-50 w-60 rounded-2xl p-2">{row({ id: "here", name: "This app", type: "Computer", is_active: false }, !!device && device === here)}{list.map((d) => row(d, d.id === device))}</div>}
    </div>
  );
}

/** Takes the place of the normal player bar while Spotify is playing. */
export function SpotifyBar() {
  const s = useSpotify();
  const { track: t, playing, shuffle, repeat } = s.playback;
  const [pos, setPos] = useState(0);
  useEffect(() => { setPos(spotifyPosition()); if (!playing) return; const id = window.setInterval(() => setPos(spotifyPosition()), 500); return () => window.clearInterval(id); }, [playing, s.playback]);
  return (
    <footer className="glass relative z-20 mx-3 mb-3 grid h-[84px] shrink-0 grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)_minmax(0,1fr)] items-center gap-6 rounded-[26px] px-5" aria-label="Spotify player">
      <div className="flex min-w-0 items-center gap-3">
        <Artwork src={t?.image} title={t?.name} size={52} rounded="rounded" />
        <div className="min-w-0"><div className="truncate text-[13.5px] font-semibold">{t?.name ?? "Spotify"}</div><div className="truncate text-[12px] text-white/70">{t?.artists}</div>{t && <OnSpotify url={t.url} label="Playing from Spotify" />}</div>
      </div>
      <div className="flex flex-col items-center gap-1">
        <div className="flex items-center gap-2">
          <button className={`icon-btn ${shuffle ? "text-accent2" : ""}`} aria-label="Shuffle" aria-pressed={shuffle} onClick={() => s.setShuffle(!shuffle)}><Shuffle className="h-4 w-4" /></button>
          <button className="icon-btn" aria-label="Previous" onClick={s.previous}><SkipBack className="h-4 w-4" fill="currentColor" /></button>
          <button className="play-btn h-10 w-10" aria-label={playing ? "Pause" : "Play"} onClick={s.toggle}>{playing ? <Pause className="h-4 w-4" fill="currentColor" /> : <Play className="ml-0.5 h-4 w-4" fill="currentColor" />}</button>
          <button className="icon-btn" aria-label="Next" onClick={s.next}><SkipForward className="h-4 w-4" fill="currentColor" /></button>
          <button className={`icon-btn ${repeat !== "off" ? "text-accent2" : ""}`} aria-label={`Repeat: ${repeat}`} onClick={s.cycleRepeat}>{repeat === "track" ? <Repeat1 className="h-4 w-4" /> : <Repeat className="h-4 w-4" />}</button>
        </div>
        <div className="flex w-full items-center gap-3 text-[11.5px] tabular-nums text-white/65"><span className="w-10 text-right">{fmtTime(pos / 1000)}</span><Slider label="Seek" min={0} max={Math.max(1, t?.durationMs ?? 1)} step={1000} value={pos} onChange={setPos} onCommit={s.seek} /><span className="w-10">{fmtTime((t?.durationMs ?? 0) / 1000)}</span></div>
      </div>
      <div className="flex items-center justify-end gap-2"><Devices /><Volume2 className="h-4 w-4 text-white/70" /><div className="w-24"><Slider label="Spotify volume" min={0} max={1} value={s.volume} onChange={(v) => useSpotify.setState({ volume: v })} onCommit={s.setVolume} /></div></div>
    </footer>
  );
}
