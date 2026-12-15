// Your profile: name, picture, banner, bio and accent, plus your sound library and all-time stats.
// Stored on this device. Sharing profiles between people/devices needs online accounts (planned).
import { Camera, Check, Disc3, Heart, ImagePlus, ListMusic, Pencil, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type ListeningSummary, type Playlist, type Track } from "../lib/api";
import { BUILTIN_PACKS } from "../lib/packs";
import { toast, useUi } from "../store/ui";
import { usePlayer } from "../store/player";
import { Artwork, PageHeader, Toggle } from "../components/ui";

export interface Profile {
  name: string;
  bio: string;
  /** Square picture as a small JPEG data URL (resized on import). */
  avatar: string | null;
  /** Banner image data URL, or null for the gradient. */
  banner: string | null;
  /** Gradient preset when there's no banner image. */
  bannerStyle: number;
  showLibrary: boolean;
  createdAt: number;
}

export const DEFAULT_PROFILE: Profile = { name: "", bio: "", avatar: null, banner: null, bannerStyle: 0, showLibrary: true, createdAt: 0 };

export const BANNERS = [
  "linear-gradient(120deg, rgb(var(--accent)), rgb(var(--accent2)))",
  "linear-gradient(120deg, #0f172a, #7c3aed 55%, #22d3ee)",
  "linear-gradient(120deg, #111827, #0d9488 60%, #a3e635)",
  "linear-gradient(120deg, #1e1b4b, #db2777 60%, #f59e0b)",
  "radial-gradient(circle at 20% 30%, #38bdf8 0, transparent 40%), radial-gradient(circle at 80% 60%, #a855f7 0, transparent 45%), #0b1020",
];

/** Load an image file, crop to the aspect ratio and shrink it, as a JPEG data URL. */
export function resizeImage(file: File, w: number, h: number): Promise<string> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => {
      const c = document.createElement("canvas");
      c.width = w;
      c.height = h;
      const g = c.getContext("2d")!;
      const scale = Math.max(w / img.width, h / img.height);
      const sw = w / scale, sh = h / scale;
      g.drawImage(img, (img.width - sw) / 2, (img.height - sh) / 2, sw, sh, 0, 0, w, h);
      URL.revokeObjectURL(img.src);
      resolve(c.toDataURL("image/jpeg", 0.86));
    };
    img.onerror = () => reject(new Error("That file isn't an image HumbleBountyHunter can read"));
    img.src = URL.createObjectURL(file);
  });
}

export function Avatar({ profile, size = 40 }: { profile: Profile; size?: number }) {
  const initial = (profile.name || "You").trim()[0]?.toUpperCase() ?? "Y";
  return profile.avatar
    ? <img src={profile.avatar} alt="" className="shrink-0 rounded-full object-cover" style={{ width: size, height: size }} />
    : <span className="grid shrink-0 place-items-center rounded-full bg-gradient-to-br from-accent to-accent2 font-display font-semibold" style={{ width: size, height: size, fontSize: size * 0.42 }}>{initial}</span>;
}

export function ProfilePage() {
  const { settings, setSetting, go } = useUi();
  const profile = { ...DEFAULT_PROFILE, ...settings.profile };
  const [edit, setEdit] = useState(!settings.profile?.name);
  const [draft, setDraft] = useState<Profile>(profile);
  const [stats, setStats] = useState<ListeningSummary | null>(null);
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [favs, setFavs] = useState<Track[]>([]);
  const avatarIn = useRef<HTMLInputElement>(null);
  const bannerIn = useRef<HTMLInputElement>(null);
  const playTracks = usePlayer((s) => s.playTracks);

  useEffect(() => {
    api.listeningSummary(0, Math.floor(Date.now() / 1000) + 60, -new Date().getTimezoneOffset()).then(setStats).catch(() => {});
    api.playlists().then(setPlaylists).catch(() => {});
    api.tracks({ favouritesOnly: true, sort: "added", desc: true, limit: 12 }).then((r) => setFavs(r.rows)).catch(() => {});
  }, []);

  const save = () => {
    setSetting("profile", { ...draft, name: draft.name.trim() || "Listener", createdAt: profile.createdAt || Date.now() });
    setEdit(false);
  };
  const pick = async (f: File | undefined, kind: "avatar" | "banner") => {
    if (!f) return;
    try {
      const url = kind === "avatar" ? await resizeImage(f, 320, 320) : await resizeImage(f, 1500, 420);
      setDraft((d) => ({ ...d, [kind]: url }));
    } catch (e) {
      toast(String(e), "error");
    }
  };
  const p = edit ? draft : profile;
  const packs = [...settings.customPacks, ...BUILTIN_PACKS];
  const favPacks = settings.favouritePacks.map((id) => packs.find((x) => x.id === id)).filter(Boolean);

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Profile" subtitle="How you appear in HumbleBountyHunter. Saved on this device." />
      <div className="glass relative mb-5 overflow-hidden rounded-[28px]">
        <div className="relative h-44" style={{ background: p.banner ? `center/cover url("${p.banner}")` : BANNERS[p.bannerStyle % BANNERS.length] }}>
          {edit && (
            <div className="absolute right-4 top-4 flex gap-2">
              {BANNERS.map((b, i) => <button key={i} aria-label={`Banner style ${i + 1}`} onClick={() => setDraft((d) => ({ ...d, banner: null, bannerStyle: i }))} className={`h-7 w-7 rounded-full border-2 ${!p.banner && p.bannerStyle === i ? "border-white" : "border-white/30"}`} style={{ background: b }} />)}
              <button className="chip bg-black/40" onClick={() => bannerIn.current?.click()}><ImagePlus className="h-3.5 w-3.5" /> Image</button>
              <input ref={bannerIn} type="file" accept="image/*" className="hidden" onChange={(e) => { pick(e.target.files?.[0], "banner"); e.target.value = ""; }} />
            </div>
          )}
        </div>
        <div className="relative flex flex-wrap items-end gap-5 px-7 pb-6">
          <div className="relative -mt-14 rounded-full ring-4 ring-ink-900">
            <Avatar profile={p} size={112} />
            {edit && (
              <>
                <button className="absolute bottom-1 right-1 grid h-9 w-9 place-items-center rounded-full bg-white text-ink-900 shadow-lg" aria-label="Change profile picture" onClick={() => avatarIn.current?.click()}><Camera className="h-4 w-4" /></button>
                <input ref={avatarIn} type="file" accept="image/*" className="hidden" onChange={(e) => { pick(e.target.files?.[0], "avatar"); e.target.value = ""; }} />
              </>
            )}
          </div>
          <div className="min-w-[240px] flex-1 pt-3">
            {edit ? (
              <div className="space-y-2">
                <input className="input font-display text-[18px] font-semibold" placeholder="Your name" maxLength={32} value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} aria-label="Profile name" />
                <input className="input text-[13px]" placeholder="A short bio — what you're listening to lately" maxLength={140} value={draft.bio} onChange={(e) => setDraft({ ...draft, bio: e.target.value })} aria-label="Bio" />
              </div>
            ) : (
              <>
                <div className="font-display text-[26px] font-semibold">{profile.name || "Listener"}</div>
                {profile.bio && <div className="text-[13.5px] text-white/60">{profile.bio}</div>}
                {profile.createdAt > 0 && <div className="mt-1 text-[11.5px] text-white/35">On HumbleBountyHunter since {new Date(profile.createdAt).toLocaleDateString()}</div>}
              </>
            )}
          </div>
          <div className="flex gap-2">
            {edit ? (
              <>
                {settings.profile?.name && <button className="btn" onClick={() => { setDraft(profile); setEdit(false); }}><X className="h-4 w-4" /> Cancel</button>}
                {draft.avatar && <button className="btn" onClick={() => setDraft({ ...draft, avatar: null })}>Remove picture</button>}
                <button className="btn-primary" onClick={save}><Check className="h-4 w-4" /> Save profile</button>
              </>
            ) : (
              <button className="btn" onClick={() => { setDraft(profile); setEdit(true); }}><Pencil className="h-4 w-4" /> Edit profile</button>
            )}
          </div>
        </div>
        {edit && (
          <div className="flex items-center justify-between border-t border-white/[0.06] px-7 py-3">
            <div><div className="text-[13px] font-medium">Show my sound library on my profile</div><div className="text-[11.5px] text-white/40">Playlists, favourites and favourite packs below. When online profiles arrive, this decides what others can see.</div></div>
            <Toggle label="Show library" on={draft.showLibrary} onChange={(v) => setDraft({ ...draft, showLibrary: v })} />
          </div>
        )}
      </div>

      {stats && (
        <div className="mb-5 grid gap-4 md:grid-cols-4">
          {[
            ["Minutes listened", Math.round(stats.minutes).toLocaleString()],
            ["Songs played", stats.tracks.toLocaleString()],
            ["Artists", stats.artists.toLocaleString()],
            ["Favourite speed", stats.favouriteSpeed != null ? `${stats.favouriteSpeed.toFixed(2)}x` : "—"],
          ].map(([l, v]) => (
            <div key={l} className="glass rounded-3xl p-5"><div className="text-[11.5px] uppercase tracking-wider text-white/40">{l}</div><div className="mt-1 font-display text-[26px] font-semibold grad-text">{v}</div></div>
          ))}
        </div>
      )}

      {profile.showLibrary && (
        <div className="grid gap-5 lg:grid-cols-2">
          <div className="glass rounded-3xl p-6">
            <h2 className="section-title mb-3 flex items-center gap-2"><ListMusic className="h-4 w-4 text-accent2" /> Playlists</h2>
            {playlists.length ? playlists.slice(0, 8).map((pl) => (
              <button key={pl.id} className="flex w-full items-center gap-3 rounded-xl px-2 py-1.5 text-left hover:bg-white/[0.04]" onClick={() => go({ name: "playlist", id: pl.id })}>
                <Artwork src={pl.artworks[0]} title={pl.name} size={40} rounded="rounded-lg" />
                <span className="min-w-0 flex-1"><span className="block truncate text-[13.5px] font-medium">{pl.name}</span><span className="text-[11.5px] text-white/40">{pl.trackCount} songs</span></span>
              </button>
            )) : <div className="text-[12.5px] text-white/40">No playlists yet.</div>}
          </div>
          <div className="space-y-5">
            <div className="glass rounded-3xl p-6">
              <h2 className="section-title mb-3 flex items-center gap-2"><Heart className="h-4 w-4 text-rose-400" /> Recent favourites</h2>
              <div className="grid grid-cols-6 gap-2">
                {favs.slice(0, 12).map((t, i) => <button key={t.id} title={`${t.title} — ${t.artist ?? ""}`} onClick={() => playTracks(favs.map((x) => x.id), i)}><Artwork src={t.artwork} title={t.title} size="100%" rounded="rounded-xl" className="aspect-square" /></button>)}
              </div>
              {!favs.length && <div className="text-[12.5px] text-white/40">Heart songs to see them here.</div>}
            </div>
            <div className="glass rounded-3xl p-6">
              <h2 className="section-title mb-3 flex items-center gap-2"><Disc3 className="h-4 w-4 text-accent2" /> Favourite Audio Packs</h2>
              <div className="flex flex-wrap gap-1.5">{favPacks.length ? favPacks.map((pk) => <span key={pk!.id} className="chip">{pk!.name}</span>) : <span className="text-[12.5px] text-white/40">Heart packs in Viral Audio.</span>}</div>
              {stats?.topArtists[0] && <div className="mt-4 text-[12.5px] text-white/50">All-time #1 artist: <span className="font-semibold text-white">{stats.topArtists[0].item.name}</span></div>}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
