// SoundCloud discovery through the official API, clearly marked and attributed.
import { isMac } from "../lib/platform";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Ban, Cloud, ExternalLink, Heart, KeyRound, ListEnd, ListPlus, Loader2, Lock, Play, Search, Sparkles, Timer, Unlock, User } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type ScPlaylist, type ScStatus, type ScTrack, type ScUser } from "../lib/api";
import { fmtCount, fmtTime } from "../lib/format";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Badge, ContextMenu, Empty, PageHeader, type MenuItem } from "../components/ui";

const GENRES = ["Lo-fi", "Electronic", "Hip-hop & Rap", "Drum & Bass", "House", "Ambient", "Synthwave", "Phonk", "Piano", "Gaming"];

function Availability({ t }: { t: ScTrack }) {
  if (t.availability === "blocked") return <Badge tone="bad" title="Not streamable through the API (region or rights restrictions)"><Ban className="h-3 w-3" /> Unavailable</Badge>;
  if (t.availability === "unavailable") return <Badge tone="bad">Not streamable</Badge>;
  if (t.availability === "preview") return <Badge tone="warn" title="Only a 30-second preview is available"><Timer className="h-3 w-3" /> Preview</Badge>;
  return t.modifiable
    ? <Badge tone="accent" title={`${t.licenseLabel}: the uploader allows adaptations, so speed and pitch controls work`}><Unlock className="h-3 w-3" /> Speed OK</Badge>
    : <Badge tone="neutral" title={`${t.licenseLabel}: plays as published at 1.00x — SoundCloud's API terms don't allow modifying this upload`}><Lock className="h-3 w-3" /> 1.00x only</Badge>;
}

export function ScTrackRow({ t, i, list }: { t: ScTrack; i: number; list: ScTrack[] }) {
  const p = usePlayer();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const playable = t.availability === "playable" || t.availability === "preview";
  const items: MenuItem[] = [
    { label: "Play", icon: <Play className="h-4 w-4" />, disabled: !playable, onClick: () => p.playSc(list, i) },
    { label: "Add to queue", icon: <ListEnd className="h-4 w-4" />, disabled: !playable, onClick: async () => p.enqueue(await api.scRemember([t])) },
    { label: "Add to playlist…", icon: <ListPlus className="h-4 w-4" />, disabled: !playable, onClick: async () => useUi.setState({ dialog: { kind: "addToPlaylist", trackIds: await api.scRemember([t]) } }) },
    { label: "Add to favourites", icon: <Heart className="h-4 w-4" />, onClick: async () => { const [id] = await api.scRemember([t]); await api.setFavourite(id, true); useUi.getState().bumpLibrary(); toast("Saved to favourites", "success"); } },
    { divider: true, label: "" },
    { label: "Open on SoundCloud", icon: <ExternalLink className="h-4 w-4" />, disabled: !t.permalink, onClick: () => t.permalink && openUrl(t.permalink) },
    { label: `Open ${t.user ?? "uploader"}'s profile`, icon: <User className="h-4 w-4" />, disabled: !t.userUrl, onClick: () => t.userUrl && openUrl(t.userUrl) },
  ];
  return (
    <div
      className={`group grid grid-cols-[36px_minmax(220px,2fr)_minmax(120px,1fr)_140px_80px_64px_36px] items-center gap-3 rounded-xl px-3 py-2 text-[13px] ${playable ? "hover:bg-white/[0.045]" : "opacity-55"}`}
      onDoubleClick={() => playable && p.playSc(list, i)}
      onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY }); }}
    >
      <button className="icon-btn h-8 w-8" disabled={!playable} aria-label={`Play ${t.title}`} onClick={() => p.playSc(list, i)}>
        <Play className="h-3.5 w-3.5" fill="currentColor" />
      </button>
      <div className="flex min-w-0 items-center gap-3">
        <Artwork src={t.artwork} title={t.title} size={42} rounded="rounded-md" />
        <div className="min-w-0">
          <div className="truncate font-medium">{t.title}</div>
          <button className="truncate text-[12px] text-white/65 hover:text-white hover:underline" onClick={() => t.userUrl && openUrl(t.userUrl)}>{t.user}</button>
        </div>
      </div>
      <span className="truncate text-white/65">{t.genre || "—"}</span>
      <Availability t={t} />
      <span className="text-[12px] tabular-nums text-white/60">{fmtCount(t.plays)} plays</span>
      <span className="tabular-nums text-white/65">{fmtTime(t.duration)}</span>
      <button className="icon-btn h-8 w-8 opacity-60 group-hover:opacity-100" aria-label="Open on SoundCloud" title="Open on SoundCloud" onClick={() => t.permalink && openUrl(t.permalink)}><ExternalLink className="h-3.5 w-3.5" /></button>
      <ContextMenu at={menu} items={items} onClose={() => setMenu(null)} />
    </div>
  );
}

export function SoundCloudPage() {
  const [status, setStatus] = useState<ScStatus | null>(null);
  const [kind, setKind] = useState<"tracks" | "users" | "playlists">("tracks");
  const search = useUi((s) => s.search);
  const [q, setQ] = useState(search || "");
  const [genre, setGenre] = useState<string | undefined>();
  const [items, setItems] = useState<(ScTrack | ScUser | ScPlaylist)[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [detail, setDetail] = useState<{ title: string; tracks: ScTrack[] } | null>(null);
  const go = useUi((s) => s.go);

  useEffect(() => { api.scStatus().then(setStatus).catch(() => {}); }, []);

  const run = async (more = false) => {
    if (!q.trim() && !genre) return;
    setLoading(true);
    setError(null);
    setDetail(null);
    try {
      const r = await api.scSearch<ScTrack | ScUser | ScPlaylist>(kind, q.trim(), genre, more ? next ?? undefined : undefined);
      setItems(more ? [...items, ...r.items] : r.items);
      setNext(r.next);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => { if (status?.hasCredentials && (q || genre)) run(); }, [kind, genre, status?.hasCredentials]);

  const header = (
    <PageHeader
      title="SoundCloud"
      subtitle={<span className="flex items-center gap-2">Search through SoundCloud's official API · <span className="text-orange-300">Powered by SoundCloud</span></span>}
    >
      {status?.signedIn ? <Badge tone="sc">Signed in</Badge> : status?.hasCredentials ? <button className="btn" onClick={() => go({ name: "settings", section: "soundcloud" })}>Connect account</button> : null}
    </PageHeader>
  );

  if (status && !status.hasCredentials) {
    return (
      <>
        {header}
        <Empty
          icon={<KeyRound className="h-7 w-7" />}
          title="Connect SoundCloud's API"
          body={`SoundCloud requires every app to use its own registered credentials. Register an app at soundcloud.com/you/apps, then paste its client ID and secret in Settings → SoundCloud. They're stored in ${isMac ? "your Mac's Keychain" : "Windows Credential Manager"}, not in HumbleBountyHunter's files.`}
          action={<div className="flex gap-2"><button className="btn-primary" onClick={() => go({ name: "settings", section: "soundcloud" })}>Open SoundCloud settings</button><button className="btn" onClick={() => openUrl("https://soundcloud.com/you/apps")}>Register an app <ExternalLink className="h-3.5 w-3.5" /></button></div>}
        />
      </>
    );
  }

  const tracks = items as ScTrack[];
  return (
    <div className="h-full overflow-y-auto">
      {header}
      <div className="glass mb-5 rounded-3xl p-4">
        <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); setGenre(undefined); run(); }}>
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-white/60" />
            <input className="input pl-10" value={q} onChange={(e) => setQ(e.target.value)} placeholder="Search SoundCloud tracks, artists or playlists" aria-label="Search SoundCloud" />
          </div>
          <button className="btn-primary h-10 px-5" disabled={loading}>{loading ? <Loader2 className="h-4 w-4 animate-spin" /> : "Search"}</button>
        </form>
        <div className="mt-3 flex flex-wrap items-center gap-1.5">
          {(["tracks", "users", "playlists"] as const).map((k) => <button key={k} className={`chip capitalize ${kind === k ? "chip-on" : ""}`} onClick={() => setKind(k)}>{k === "users" ? "Artists" : k}</button>)}
          <div className="mx-1 h-5 w-px bg-white/10" />
          {kind === "tracks" && GENRES.map((g) => <button key={g} className={`chip ${genre === g ? "chip-on" : ""}`} onClick={() => { setGenre(genre === g ? undefined : g); }}>{g}</button>)}
        </div>
      </div>

      <div className="mb-4 flex items-start gap-2 rounded-2xl bg-white/[0.03] p-3 text-[12px] leading-relaxed text-white/70">
        <Sparkles className="mt-0.5 h-4 w-4 shrink-0 text-accent2" />
        <span>HumbleBountyHunter's speed and pitch engine works on SoundCloud tracks whose uploader chose a Creative Commons licence that allows adaptations (<b className="text-white/70">Speed OK</b>). Everything else plays exactly as published at 1.00x, because SoundCloud's API terms don't permit modifying uploads without the creator's consent.</span>
      </div>

      {error && <div className="mb-4 rounded-2xl border border-rose-500/25 bg-rose-500/10 p-3 text-[13px] text-rose-200">{error}</div>}

      {detail ? (
        <section>
          <button className="chip mb-3" onClick={() => setDetail(null)}>← Back to results</button>
          <h2 className="section-title mb-3">{detail.title}</h2>
          {detail.tracks.map((t, i) => <ScTrackRow key={t.urn} t={t} i={i} list={detail.tracks} />)}
        </section>
      ) : kind === "tracks" ? (
        tracks.map((t, i) => <ScTrackRow key={`${t.urn}-${i}`} t={t} i={i} list={tracks} />)
      ) : kind === "users" ? (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-3">
          {(items as ScUser[]).map((u) => (
            <button key={u.urn} className="rounded-2xl p-3 text-center transition hover:bg-white/[0.05]" onClick={async () => setDetail({ title: `Tracks by ${u.username}`, tracks: await api.scUserTracks(u.urn) })}>
              <Artwork src={u.avatar} title={u.username} size="100%" rounded="rounded-full" className="aspect-square" />
              <div className="mt-2 truncate font-semibold">{u.username}</div>
              <div className="text-[11.5px] text-white/65">{fmtCount(u.followers)} followers · {u.tracks ?? 0} tracks</div>
            </button>
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-3">
          {(items as ScPlaylist[]).map((pl) => (
            <button key={pl.urn} className="rounded-2xl p-3 text-left transition hover:bg-white/[0.05]" onClick={async () => setDetail({ title: pl.title, tracks: await api.scPlaylistTracks(pl.urn) })}>
              <Artwork src={pl.artwork} title={pl.title} size="100%" rounded="rounded-xl" className="aspect-square" />
              <div className="mt-2 truncate font-semibold">{pl.title}</div>
              <div className="truncate text-[11.5px] text-white/65">{pl.user} · {pl.trackCount ?? 0} tracks</div>
            </button>
          ))}
        </div>
      )}

      {!items.length && !loading && !error && !detail && (
        <Empty icon={<Cloud className="h-7 w-7" />} title="Find something new" body="Search, or pick a genre to explore public tracks." />
      )}
      {next && !detail && <div className="py-6 text-center"><button className="btn" disabled={loading} onClick={() => run(true)}>{loading ? <Loader2 className="h-4 w-4 animate-spin" /> : "Load more"}</button></div>}
    </div>
  );
}
