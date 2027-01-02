// Queue drawer, dialogs (add to playlist, new playlist, edit track) and the mini player window.
import { AnimatePresence, motion } from "framer-motion";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Check, GripVertical, Heart, Maximize2, Minus, Search, Pause, Pin, PinOff, Play, Plus, Radio, SkipBack, SkipForward, Volume2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, emit, on, thumbSrc, type AudioParams, type HistoryEntry, type Playlist, type Status, type Track } from "../lib/api";
import { fmtSpeed, fmtTime } from "../lib/format";
import { ensureTracks, usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Modal, Slider, Toggle } from "./ui";
import { SmartPlaylistDialog } from "./SmartPlaylist";
import { Glow } from "./Glow";
import { enableDragging } from "../lib/platform";

export function QueuePanel() {
  const open = useUi((s) => s.queueOpen);
  return <AnimatePresence>{open && <OpenQueue key="queue" />}</AnimatePresence>;
}

/** Only exists while the queue is open, so a closed queue costs nothing. */
function OpenQueue() {
  const open = true;
  const queue = usePlayer((s) => s.queue), order = usePlayer((s) => s.order), pos = usePlayer((s) => s.pos), tracks = usePlayer((s) => s.tracks);
  const { jumpTo, removeAt, moveInQueue, clearQueue } = usePlayer.getState();
  useEffect(() => { ensureTracks(order.slice(pos + 1, pos + 300).map((i) => queue[i])); }, [queue, order, pos]);
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [tab, setTab] = useState<"next" | "history">("next");
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const current = usePlayer((s) => s.current);
  const radio = usePlayer((s) => s.radio);
  useEffect(() => { if (open && tab === "history") api.history(30).then(setHistory).catch(() => {}); }, [open, tab, current?.id]);
  const saveQueue = async () => {
    const ids = [current?.id, ...upcoming.map((u) => u.t?.id)].filter((x): x is number => x != null);
    if (!ids.length) return;
    const id = await api.createPlaylist(`Queue ${new Date().toLocaleDateString()}`, Array.from(new Set(ids)));
    useUi.getState().bumpLibrary();
    toast(`Saved ${ids.length} songs as a playlist`, "success");
    useUi.setState({ queueOpen: false });
    useUi.getState().go({ name: "playlist", id });
  };
  const upcoming = order.slice(pos + 1, pos + 300).map((qi, k) => ({ t: tracks[queue[qi]], oi: pos + 1 + k }));
  return (
        <motion.aside
          initial={{ x: 380, opacity: 0 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: 380, opacity: 0 }}
          transition={{ type: "spring", stiffness: 380, damping: 36 }}
          className="glass-strong absolute bottom-3 right-3 top-3 z-40 flex w-[360px] flex-col rounded-3xl p-4 shadow-glass"
          aria-label="Queue"
        >
          <div className="mb-3 flex items-center justify-between">
            <h2 className="font-display text-[16px] font-semibold">Queue</h2>
            <div className="flex items-center gap-1">
              <button className="chip" onClick={saveQueue} title="Save now playing + up next as a playlist">Save</button>
              <button className="chip" onClick={clearQueue}>Clear</button>
              <button className="icon-btn" aria-label="Close queue" onClick={() => useUi.setState({ queueOpen: false })}><X className="h-4 w-4" /></button>
            </div>
          </div>
          {radio && (
            <div className="mb-3 flex items-center gap-2.5 rounded-2xl bg-accent/15 px-3 py-2 text-[12.5px]"><Radio className="h-4 w-4 shrink-0 text-accent2" /><span className="min-w-0 flex-1 truncate">Radio from “{radio.title}”</span><button className="chip h-6 px-2" onClick={() => usePlayer.getState().stopRadio()}>Stop</button></div>
          )}
          {current && (
            <>
              <div className="label mb-2">Now playing</div>
              <div className="mb-4 flex items-center gap-3 rounded-2xl bg-white/[0.05] p-2.5">
                <Artwork src={current.artwork} title={current.title} size={44} />
                <div className="min-w-0">
                  <div className="truncate text-[13px] font-semibold text-accent2">{current.title}</div>
                  <div className="truncate text-[12px] text-white/65">{current.artist ?? current.scUser}</div>
                </div>
              </div>
            </>
          )}
          <div className="mb-2 flex gap-1.5">
            <button className={`chip h-7 text-[12px] ${tab === "next" ? "chip-on" : ""}`} onClick={() => setTab("next")}>Up next · {Math.max(0, order.length - pos - 1)}</button>
            <button className={`chip h-7 text-[12px] ${tab === "history" ? "chip-on" : ""}`} onClick={() => setTab("history")}>Recently played</button>
          </div>
          {tab === "history" ? (
            <div className="-mx-1 flex-1 space-y-0.5 overflow-y-auto px-1">
              {history.map((h, i) => (
                <div key={`${h.playedAt}-${i}`} className="group flex items-center gap-2.5 rounded-xl px-1.5 py-1.5 hover:bg-white/[0.05]" onDoubleClick={() => usePlayer.getState().playTracks([h.track.id])}>
                  <Artwork src={h.track.artwork} title={h.track.title} size={34} rounded="rounded-md" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[12.5px] font-medium">{h.track.title}</div>
                    <div className="truncate text-[11.5px] text-white/65">{h.track.artist ?? h.track.scUser}</div>
                  </div>
                  <button className="icon-btn hidden h-7 w-7 group-hover:inline-flex" aria-label="Play next" title="Play next" onClick={() => usePlayer.getState().enqueue([h.track.id], true)}><Plus className="h-3.5 w-3.5" /></button>
                </div>
              ))}
              {!history.length && <p className="px-2 py-6 text-center text-[12.5px] text-white/60">Nothing played yet.</p>}
            </div>
          ) : (
          <div className="-mx-1 flex-1 space-y-0.5 overflow-y-auto px-1">
            {upcoming.map(({ t, oi }) =>
              t ? (
                <div
                  key={`${oi}-${t.id}`}
                  draggable
                  onDragStart={() => setDragFrom(oi)}
                  onDragOver={(e) => e.preventDefault()}
                  onDrop={() => { if (dragFrom != null) moveInQueue(dragFrom, oi); setDragFrom(null); }}
                  onDoubleClick={() => jumpTo(oi)}
                  className="group flex items-center gap-2.5 rounded-xl px-1.5 py-1.5 hover:bg-white/[0.05]"
                >
                  <GripVertical className="h-4 w-4 shrink-0 cursor-grab text-white/45 group-hover:text-white/70" />
                  <Artwork src={t.artwork} title={t.title} size={34} rounded="rounded-md" />
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-[12.5px] font-medium">{t.title}</div>
                    <div className="truncate text-[11.5px] text-white/65">{t.artist ?? t.scUser}</div>
                  </div>
                  <span className="text-[11.5px] tabular-nums text-white/60 group-hover:hidden">{fmtTime(t.duration)}</span>
                  <button className="icon-btn hidden h-7 w-7 group-hover:inline-flex" aria-label="Remove from queue" onClick={() => removeAt(oi)}><X className="h-3.5 w-3.5" /></button>
                </div>
              ) : null,
            )}
            {!upcoming.length && <p className="px-2 py-6 text-center text-[12.5px] text-white/60">Nothing queued. Right-click any track and choose “Add to queue”.</p>}
          </div>
          )}
        </motion.aside>
  );
}

export function Dialogs() {
  const dialog = useUi((s) => s.dialog);
  const close = () => useUi.setState({ dialog: null });
  return (
    <>
      <AddToPlaylist open={dialog?.kind === "addToPlaylist"} ids={dialog?.kind === "addToPlaylist" ? dialog.trackIds : []} onClose={close} />
      <NewPlaylist open={dialog?.kind === "newPlaylist"} ids={dialog?.kind === "newPlaylist" ? dialog.trackIds : undefined} onClose={close} />
      <SmartPlaylistDialog open={dialog?.kind === "smartPlaylist"} id={dialog?.kind === "smartPlaylist" ? dialog.id : undefined}
        initial={dialog?.kind === "smartPlaylist" && dialog.rules ? { name: dialog.name ?? "", rules: dialog.rules } : null} onClose={close} />
      <EditTrack open={dialog?.kind === "editTrack"} id={dialog?.kind === "editTrack" ? dialog.trackId : null} onClose={close} />
    </>
  );
}

/** "Add to playlist": search, new playlist, Saved in (with checks) and Recently updated, staged
 *  until Done — like the reference design. Works for one track or a whole selection. */
function AddToPlaylist({ open, ids, onClose }: { open: boolean; ids: number[]; onClose: () => void }) {
  const [lists, setLists] = useState<Playlist[]>([]);
  const [initial, setInitial] = useState<Record<string, "all" | "some" | "none">>({});
  const [want, setWant] = useState<Record<string, boolean>>({});
  const [q, setQ] = useState("");
  const [creating, setCreating] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = async () => {
    const [pls, mem, tracks] = await Promise.all([api.playlists(), api.playlistMembership(ids), api.tracksByIds(ids)]);
    const init: Record<string, "all" | "some" | "none"> = {};
    const favCount = tracks.filter((t) => t.favourite).length;
    init.fav = favCount === 0 ? "none" : favCount === ids.length ? "all" : "some";
    for (const p of pls) {
      const c = mem.find((m) => m.playlistId === p.id)?.count ?? 0;
      init[String(p.id)] = c === 0 ? "none" : c >= ids.length ? "all" : "some";
    }
    setLists(pls.filter((p) => !p.rules)); // smart playlists fill themselves
    setInitial(init);
    setWant({});
  };
  useEffect(() => { if (open && ids.length) { setQ(""); setCreating(null); load(); } }, [open, ids.join(",")]);

  const state = (k: string): "all" | "some" | "none" => (k in want ? (want[k] ? "all" : "none") : initial[k] ?? "none");
  const toggle = (k: string) => setWant((w) => ({ ...w, [k]: state(k) !== "all" }));
  const changed = Object.entries(want).filter(([k, v]) => (v ? "all" : "none") !== initial[k]);

  const done = async () => {
    if (!changed.length) return onClose();
    setBusy(true);
    try {
      let added = 0, removed = 0;
      for (const [k, on] of changed) {
        if (k === "fav") for (const id of ids) await api.setFavourite(id, on);
        else await api.playlistSetMembership(Number(k), ids, on);
        on ? added++ : removed++;
      }
      for (const id of ids) await usePlayer.getState().refreshTrack(id);
      useUi.getState().bumpLibrary();
      toast(added && removed ? "Playlists updated" : added ? `Added to ${added} playlist${added > 1 ? "s" : ""}` : `Removed from ${removed} playlist${removed > 1 ? "s" : ""}`, "success");
      onClose();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      setBusy(false);
    }
  };

  const create = async () => {
    const name = (creating ?? "").trim() || "New playlist";
    const id = await api.createPlaylist(name);
    await load();
    setWant((w) => ({ ...w, [String(id)]: true }));
    setCreating(null);
  };

  const match = (name: string) => name.toLowerCase().includes(q.trim().toLowerCase());
  const saved = lists.filter((p) => initial[String(p.id)] !== "none" && match(p.name));
  const others = lists.filter((p) => initial[String(p.id)] === "none" && match(p.name)).sort((a, b) => b.updatedAt - a.updatedAt);
  const favRow = match("Favourites") || match("Liked");

  const Row = ({ k, title, sub, art }: { k: string; title: string; sub: string; art: React.ReactNode }) => {
    const st = state(k);
    return (
      <button className="flex w-full items-center gap-3 rounded-xl px-2 py-1.5 text-left transition hover:bg-white/[0.06]" onClick={() => toggle(k)} role="checkbox" aria-checked={st === "all" ? true : st === "some" ? "mixed" : false}>
        {art}
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[13.5px] font-medium">{title}</span>
          <span className="block truncate text-[11.5px] text-white/65">{sub}</span>
        </span>
        <span className={`grid h-5 w-5 shrink-0 place-items-center rounded-full border transition ${st === "none" ? "border-white/30" : "border-transparent bg-gradient-to-br from-accent to-accent2 shadow-glow"}`}>
          {st === "all" && <Check className="h-3 w-3 text-white" strokeWidth={3} />}
          {st === "some" && <Minus className="h-3 w-3 text-white" strokeWidth={3} />}
        </span>
      </button>
    );
  };

  return (
    <Modal open={open} onClose={onClose} title="Add to playlist" width={340}>
      <div className="-mt-1">
        <div className="relative mb-2">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-white/60" />
          <input autoFocus className="input h-9 pl-9 text-[13px]" placeholder="Find a playlist" value={q} onChange={(e) => setQ(e.target.value)} aria-label="Find a playlist" />
        </div>
        {creating == null ? (
          <button className="flex w-full items-center gap-3 rounded-xl px-2 py-2 text-left text-[13.5px] font-medium hover:bg-white/[0.06]" onClick={() => setCreating(q.trim())}>
            <Plus className="h-5 w-5" /> New playlist
          </button>
        ) : (
          <form className="flex gap-2 py-1" onSubmit={(e) => { e.preventDefault(); create(); }}>
            <input autoFocus className="input h-9 text-[13px]" placeholder="Playlist name" value={creating} onChange={(e) => setCreating(e.target.value)} aria-label="New playlist name" />
            <button className="btn-primary h-9" type="submit">Create</button>
          </form>
        )}
        <div className="my-2 h-px bg-white/[0.07]" />
        <div className="max-h-[340px] overflow-y-auto pr-1">
          {(favRow && initial.fav !== "none") || saved.length ? <div className="px-2 pb-1 pt-1 text-[12px] font-semibold text-white/[0.72]">Saved in</div> : null}
          {favRow && initial.fav !== "none" && <Row k="fav" title="Favourites" sub={`${ids.length > 1 ? `${ids.length} selected` : "Liked"}`} art={<FavArt />} />}
          {saved.map((p) => <Row key={p.id} k={String(p.id)} title={p.name} sub={`${p.trackCount} song${p.trackCount === 1 ? "" : "s"}`} art={<Artwork src={p.artworks[0]} title={p.name} size={40} rounded="rounded-lg" />} />)}
          {(favRow && initial.fav === "none") || others.length ? <div className="px-2 pb-1 pt-3 text-[12px] font-semibold text-white/[0.72]">Recently updated</div> : null}
          {favRow && initial.fav === "none" && <Row k="fav" title="Favourites" sub="Liked" art={<FavArt />} />}
          {others.map((p) => <Row key={p.id} k={String(p.id)} title={p.name} sub={`${p.trackCount} song${p.trackCount === 1 ? "" : "s"}`} art={<Artwork src={p.artworks[0]} title={p.name} size={40} rounded="rounded-lg" />} />)}
          {!saved.length && !others.length && q && <div className="px-2 py-4 text-center text-[12.5px] text-white/65">No playlist called “{q}”</div>}
        </div>
        <div className="mt-3 flex justify-end gap-2">
          <button className="btn" onClick={onClose}>Cancel</button>
          {changed.length > 0 && <button className="btn-primary" disabled={busy} onClick={done}>Done</button>}
        </div>
      </div>
    </Modal>
  );
}

function FavArt() {
  return <span className="grid h-10 w-10 shrink-0 place-items-center rounded-lg bg-gradient-to-br from-accent to-accent2"><Heart className="h-4 w-4" fill="currentColor" /></span>;
}

function NewPlaylist({ open, ids, onClose }: { open: boolean; ids?: number[]; onClose: () => void }) {
  const [name, setName] = useState("");
  const [desc, setDesc] = useState("");
  useEffect(() => { if (open) { setName(""); setDesc(""); } }, [open]);
  const create = async () => {
    const id = await api.createPlaylist(name.trim() || "New playlist", ids, desc || undefined);
    useUi.getState().bumpLibrary();
    toast(`Created “${name.trim() || "New playlist"}”${ids?.length ? ` with ${ids.length} tracks` : ""}`, "success");
    onClose();
    useUi.getState().go({ name: "playlist", id });
  };
  return (
    <Modal open={open} onClose={onClose} title="New playlist">
      <div className="space-y-3">
        <label className="block"><span className="label">Name</span><input autoFocus className="input mt-1" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && create()} placeholder="Late-night ranked" /></label>
        <label className="block"><span className="label">Description (optional)</span><input className="input mt-1" value={desc} onChange={(e) => setDesc(e.target.value)} /></label>
        <div className="flex justify-end gap-2 pt-2"><button className="btn" onClick={onClose}>Cancel</button><button className="btn-primary" onClick={create}>Create</button></div>
      </div>
    </Modal>
  );
}

function EditTrack({ open, id, onClose }: { open: boolean; id: number | null; onClose: () => void }) {
  const [t, setT] = useState<Track | null>(null);
  const [f, setF] = useState({ title: "", artist: "", album: "", genre: "", year: "", trackNo: "" });
  const writeDefault = useUi((s) => s.settings.writeTagsToFiles);
  const [write, setWrite] = useState(writeDefault);
  useEffect(() => {
    if (!open || id == null) return;
    setWrite(writeDefault);
    api.track(id).then((x) => {
      setT(x);
      if (x) setF({ title: x.title, artist: x.artist ?? "", album: x.album ?? "", genre: x.genre ?? "", year: x.year ? String(x.year) : "", trackNo: x.trackNo ? String(x.trackNo) : "" });
    });
  }, [open, id, writeDefault]);
  const save = async () => {
    if (!t) return;
    try {
      await api.editTrack(t.id, {
        title: f.title, artist: f.artist, album: f.album, genre: f.genre,
        year: f.year ? parseInt(f.year) : undefined, trackNo: f.trackNo ? parseInt(f.trackNo) : undefined,
      }, write);
      await usePlayer.getState().refreshTrack(t.id);
      useUi.getState().bumpLibrary();
      toast(write ? "Saved to library and file tags" : "Saved to library", "success");
      onClose();
    } catch (e) {
      toast(`Couldn't save: ${e}`, "error");
    }
  };
  const field = (k: keyof typeof f, label: string, cls = "") => (
    <label className={`block ${cls}`}><span className="label">{label}</span><input className="input mt-1" value={f[k]} onChange={(e) => setF({ ...f, [k]: e.target.value })} /></label>
  );
  return (
    <Modal open={open} onClose={onClose} title="Edit track details" width={520}>
      {t && (
        <div className="space-y-3">
          <div className="flex items-center gap-3 rounded-2xl bg-white/[0.04] p-3">
            <Artwork src={t.artwork} title={t.title} size={48} />
            <div className="min-w-0 text-[12px] text-white/65"><div className="truncate">{t.path}</div><div>{t.bitrate ? `${t.bitrate} kbps · ` : ""}{fmtTime(t.duration)}</div></div>
          </div>
          {field("title", "Title")}
          <div className="grid grid-cols-2 gap-3">{field("artist", "Artist")}{field("album", "Album")}</div>
          <div className="grid grid-cols-3 gap-3">{field("genre", "Genre")}{field("year", "Year")}{field("trackNo", "Track #")}</div>
          <div className="flex items-center justify-between rounded-2xl bg-white/[0.04] p-3">
            <div><div className="text-[13px] font-medium">Also write tags into the file</div><div className="text-[11.5px] text-white/65">Off: only HumbleBountyHunter's library changes</div></div>
            <Toggle label="Write tags to file" on={write} onChange={setWrite} />
          </div>
          <div className="flex justify-end gap-2 pt-1"><button className="btn" onClick={onClose}>Cancel</button><button className="btn-primary" onClick={save}>Save</button></div>
        </div>
      )}
    </Modal>
  );
}

/** Small player in its own window (index.html#mini), for on top of windowed and borderless games. */
export function MiniPlayer() {
  useEffect(enableDragging, []);
  const [track, setTrack] = useState<Track | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [params, setParams] = useState<AudioParams | null>(null);
  const [onTop, setOnTop] = useState(true);
  const [opacity, setOpacity] = useState(0.92);
  useEffect(() => {
    document.body.style.background = "transparent";
    const subs = [
      on<{ track: Track | null; params: AudioParams }>("now-playing", (p) => { setTrack(p.track); setParams(p.params); }),
      on<Status>("player-status", setStatus),
      on<AudioParams>("params-changed", setParams),
    ];
    api.getParams().then(setParams);
    api.status().then(setStatus);
    api.settings().then((s) => { if (typeof s.miniOpacity === "number") setOpacity(s.miniOpacity); if (typeof s.miniOnTop === "boolean") setOnTop(s.miniOnTop); }).catch(() => {});
    emit("mini-action", "hello");
    return () => { subs.forEach((p) => p.then((u) => u())); };
  }, []);
  const playing = status?.state === "playing", speed = params?.speed ?? 1;
  const rate = Math.max(0.5, params?.bypass ? 1 : speed);
  const prog = status?.duration ? status.position / status.duration : 0;
  const setSpeed = (v: number) => { const s = Math.round(Math.min(2, Math.max(0.5, v)) * 100) / 100; setParams((p) => (p ? { ...p, speed: s } : p)); emit("mini-action", `speed:${s}`); api.setParams({ speed: s }); };
  const fade = (d: number) => { const v = Math.round(Math.min(1, Math.max(0.3, opacity + d)) * 100) / 100; setOpacity(v); api.setSetting("miniOpacity", v).catch(() => {}); };
  const art = thumbSrc(track?.artwork, 96);
  return (
    <div className="drag mini-shell group relative flex h-screen w-screen items-center gap-3.5 overflow-hidden p-3" style={{ opacity }} onWheel={(e) => e.ctrlKey && fade(e.deltaY < 0 ? 0.05 : -0.05)}>
      <Glow src={art} className="mini-glow" />
      <Artwork src={track?.artwork} title={track?.title} size={82} rounded="rounded-xl" className="relative shadow-lg" />
      <div className="relative min-w-0 flex-1">
        <div className="truncate pr-16 text-[13.5px] font-semibold">{track?.title ?? "HumbleBountyHunter"}</div>
        <div className="truncate pr-16 text-[12px] text-white/75">{track ? track.artist ?? track.scUser ?? "Unknown artist" : "Nothing playing"}</div>
        <div className="no-drag mt-1.5 flex items-center gap-0.5">
          <button className="icon-btn h-8 w-8" aria-label="Previous" onClick={() => emit("mini-action", "previous")}><SkipBack className="h-4 w-4" fill="currentColor" /></button>
          <button className="play-btn h-9 w-9" aria-label={playing ? "Pause" : "Play"} onClick={() => emit("mini-action", "toggle")}>
            {playing ? <Pause className="h-4 w-4" fill="currentColor" /> : <Play className="ml-0.5 h-4 w-4" fill="currentColor" />}
          </button>
          <button className="icon-btn h-8 w-8" aria-label="Next" onClick={() => emit("mini-action", "next")}><SkipForward className="h-4 w-4" fill="currentColor" /></button>
          <div className="ml-auto flex items-center rounded-full border border-white/10 bg-black/30" role="group" aria-label="Speed">
            <button className="icon-btn h-7 w-7" aria-label="Slower" onClick={() => setSpeed(speed - 0.05)}><Minus className="h-3 w-3" /></button>
            <button className="w-[46px] text-center font-display text-[12px] font-semibold tabular-nums text-white hover:text-accent2" title="Back to normal speed" onClick={() => setSpeed(1)}>{fmtSpeed(speed)}</button>
            <button className="icon-btn h-7 w-7" aria-label="Faster" onClick={() => setSpeed(speed + 0.05)}><Plus className="h-3 w-3" /></button>
          </div>
          <div className="ml-2 hidden w-[92px] items-center gap-1.5 min-[440px]:flex">
            <Volume2 className="h-3.5 w-3.5 shrink-0 text-white/65" />
            <Slider label="Volume" min={0} max={1} value={params?.volume ?? 0.8} onChange={(v) => { setParams((p) => (p ? { ...p, volume: v } : p)); api.setParams({ volume: v, muted: false }); }} />
          </div>
        </div>
        <div className="no-drag mt-1.5 flex items-center gap-2 text-[11.5px] tabular-nums text-white/65">
          <span>{fmtTime((status?.position ?? 0) / rate)}</span>
          <button className="relative h-3 flex-1" aria-label="Seek" onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(); if (status?.duration) api.seek(((e.clientX - r.left) / r.width) * status.duration); }}>
            <span className="absolute inset-x-0 top-1 h-1 overflow-hidden rounded-full bg-white/15"><span className="block h-full origin-left bg-gradient-to-r from-accent to-accent2" style={{ transform: `scaleX(${prog})` }} /></span>
          </button>
          <span>{fmtTime((status?.duration ?? 0) / rate)}</span>
        </div>
      </div>
      <div className="no-drag absolute right-1.5 top-1.5 flex opacity-0 transition-opacity focus-within:opacity-100 group-hover:opacity-100">
        <button className="icon-btn h-7 w-7" aria-label={onTop ? "Stop keeping on top" : "Keep on top"} title={onTop ? "Stays on top of games" : "Keep on top"} onClick={() => { api.miniOnTop(!onTop); setOnTop(!onTop); }}>{onTop ? <Pin className="h-3.5 w-3.5 text-accent2" /> : <PinOff className="h-3.5 w-3.5" />}</button>
        <button className="icon-btn h-7 w-7" aria-label="Open HumbleBountyHunter" onClick={() => api.showMain()}><Maximize2 className="h-3.5 w-3.5" /></button>
        <button className="icon-btn h-7 w-7" aria-label="Close mini player" onClick={() => getCurrentWindow().close()}><X className="h-3.5 w-3.5" /></button>
      </div>
    </div>
  );
}
