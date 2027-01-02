// Virtualised track table: handles libraries of any size, multi-select, context menu, drag-free.
import { useVirtualizer } from "@tanstack/react-virtual";
import { ExternalLink, Heart, Layers, Radio, ListEnd, ListPlus, ListStart, MoreHorizontal, Pencil, Play, User } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { type Track } from "../lib/api";
import { fmtAgo, fmtTime } from "../lib/format";
import { quality } from "../lib/quality";
import { usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { Artwork, Badge, ContextMenu, QualityBadge, type MenuItem } from "./ui";

export interface Column { key: string; label: string; width: string; render: (t: Track, i: number) => ReactNode; sort?: string }

interface RowActions { click: (e: React.MouseEvent, i: number) => void; play: (i: number) => void; menu: (e: React.MouseEvent, i: number) => void }
const Row = memo(function Row({ t, index, start, height, grid, columns, selected, on }: { t?: Track; index: number; start: number; height: number; grid: string; columns: Column[]; selected: boolean; on: RowActions }) {
  return (
    <div
      className={`track-row group absolute left-0 right-0 top-0 grid items-center gap-3 rounded-xl px-3 text-[13px] ${selected ? "on" : ""}`}
      style={{ height, transform: `translateY(${start}px)`, gridTemplateColumns: grid }}
      onClick={(e) => on.click(e, index)} onDoubleClick={() => on.play(index)} onContextMenu={(e) => on.menu(e, index)}
      role="row" aria-selected={selected}
    >
      {t ? columns.map((c) => <div key={c.key} className="min-w-0 truncate">{c.render(t, index)}</div>) : <div className="skeleton col-span-full h-4 rounded" />}
    </div>
  );
});

export interface TrackListProps {
  /** Total rows (may exceed loaded rows: missing rows are fetched on demand). */
  count: number;
  getRow: (i: number) => Track | undefined;
  onNeedRange?: (start: number, end: number) => void;
  onPlay: (index: number) => void;
  getAllIds?: () => Promise<number[]>;
  extraMenu?: (t: Track, index: number, selected: number[]) => MenuItem[];
  sort?: { key: string; desc: boolean };
  onSort?: (key: string) => void;
  showAlbum?: boolean;
  showAdded?: boolean;
  rowHeight?: number;
  scrollElement?: () => HTMLElement | null;
}

export function TrackList(props: TrackListProps) {
  const { count, getRow, onNeedRange, onPlay } = props;
  const compact = useUi((s) => s.settings.compact);
  const rowH = props.rowHeight ?? (compact ? 44 : 56);
  const parentRef = useRef<HTMLDivElement>(null);
  // Narrow windows drop the less important columns, so the time and heart always fit.
  const [width, setWidth] = useState(1200);
  useEffect(() => {
    if (!parentRef.current) return;
    const ro = new ResizeObserver(([e]) => setWidth(e.contentRect.width));
    ro.observe(parentRef.current);
    return () => ro.disconnect();
  }, []);
  const room = width > 820 ? 2 : width > 640 ? 1 : 0;
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [anchor, setAnchor] = useState<number | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; t: Track; i: number } | null>(null);
  const currentId = usePlayer((s) => s.current?.id);
  const playing = usePlayer((s) => s.status.state === "playing");

  const v = useVirtualizer({
    count,
    getScrollElement: () => props.scrollElement?.() ?? parentRef.current,
    estimateSize: () => rowH,
    overscan: 8,
  });
  const items = v.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items[items.length - 1]?.index ?? 0;

  useEffect(() => {
    if (!onNeedRange || !count) return;
    for (let i = first; i <= last; i++) {
      if (!getRow(i)) {
        onNeedRange(Math.max(0, first - 50), last + 150);
        break;
      }
    }
  }, [first, last, count, getRow, onNeedRange]);

  useEffect(() => setSelected(new Set()), [count]);

  const columns: Column[] = useMemo(
    () => [
      { key: "#", label: "#", width: "48px", render: (_t, i) => <span className="text-white/60 tabular-nums">{i + 1}</span> },
      {
        key: "title", label: "Title", width: "minmax(220px, 2.2fr)", sort: "title",
        render: (t) => (
          <div className="flex min-w-0 items-center gap-3">
            <Artwork src={t.artwork} title={t.album ?? t.title} size={rowH - 16} rounded="rounded-md" />
            <div className="min-w-0">
              <div className={`flex items-center gap-2 truncate font-medium ${t.id === currentId ? "text-accent2" : "text-white/90"}`}>
                {t.id === currentId && <span className={`eq-bars flex h-3 items-end gap-[2px] ${playing ? "" : "paused"}`}><span className="h-3" /><span className="h-3" /><span className="h-3" /></span>}
                <span className="truncate">{t.title}</span>
                {t.source === "soundcloud" && <Badge tone="sc">SC</Badge>}
              </div>
              {!compact && <div className="truncate text-[12px] text-white/65">{t.artist ?? t.scUser ?? "Unknown artist"}</div>}
            </div>
          </div>
        ),
      },
      ...(compact ? [{ key: "artist", label: "Artist", width: "minmax(120px,1fr)", sort: "artist", render: (t: Track) => <span className="truncate text-white/[0.72]">{t.artist ?? t.scUser ?? "—"}</span> }] : []),
      ...(props.showAlbum !== false && room > 1 ? [{ key: "album", label: "Album", width: "minmax(140px, 1.3fr)", sort: "album", render: (t: Track) => <span className="truncate text-white/70">{t.album ?? (t.source === "soundcloud" ? "SoundCloud" : "—")}</span> }] : []),
      ...(room > 0 ? [{ key: "genre", label: "Genre", width: "minmax(90px, 0.7fr)", sort: "genre", render: (t: Track) => <span className="truncate text-white/65">{t.genre ?? ""}</span> }] : []),
      { key: "quality", label: "Quality", width: "88px", render: (t) => { const q = quality(t); return q && <QualityBadge q={q} />; } },
      ...(props.showAdded ? [{ key: "added", label: "Added", width: "100px", sort: "added", render: (t: Track) => <span className="text-white/65">{fmtAgo(t.addedAt)}</span> }] : []),
      {
        key: "fav", label: "", width: "40px",
        render: (t) => (
          <button className={`icon-btn h-7 w-7 ${t.favourite ? "text-rose-400" : "opacity-0 group-hover:opacity-100"}`} aria-label="Favourite" onClick={(e) => { e.stopPropagation(); usePlayer.getState().toggleFavourite(t.id); }}>
            <Heart className="h-3.5 w-3.5" fill={t.favourite ? "currentColor" : "none"} />
          </button>
        ),
      },
      { key: "duration", label: "Time", width: "64px", sort: "duration", render: (t) => <span className="tabular-nums text-white/65">{t.duration > 0 ? fmtTime(t.duration) : <span title="Length not known yet: it is being measured in the background">—</span>}</span> },
      {
        key: "more", label: "", width: "40px",
        render: (t, i) => (
          <button className="icon-btn h-7 w-7 opacity-0 group-hover:opacity-100" aria-label="More" onClick={(e) => { e.stopPropagation(); setMenu({ x: e.clientX, y: e.clientY, t, i }); }}>
            <MoreHorizontal className="h-4 w-4" />
          </button>
        ),
      },
    ],
    [compact, rowH, currentId, playing, props.showAlbum, props.showAdded, room],
  );
  const grid = columns.map((c) => c.width).join(" ");

  const click = (e: React.MouseEvent, i: number) => {
    const t = getRow(i);
    if (!t) return;
    if (e.shiftKey && anchor != null) {
      const s = new Set<number>();
      for (let k = Math.min(anchor, i); k <= Math.max(anchor, i); k++) { const r = getRow(k); if (r) s.add(r.id); }
      setSelected(s);
    } else if (e.ctrlKey || e.metaKey) {
      const s = new Set(selected);
      s.has(t.id) ? s.delete(t.id) : s.add(t.id);
      setSelected(s);
      setAnchor(i);
    } else {
      setSelected(new Set([t.id]));
      setAnchor(i);
    }
  };

  // One unchanging handler for all rows, so scrolling doesn't redraw the ones already there.
  const acts = useRef<RowActions>({ click, play: onPlay, menu: () => {} });
  acts.current = {
    click,
    play: (i) => { if (getRow(i)) onPlay(i); },
    menu: (e, i) => {
      e.preventDefault();
      const t = getRow(i);
      if (!t) return;
      if (!selected.has(t.id)) setSelected(new Set([t.id]));
      setMenu({ x: e.clientX, y: e.clientY, t, i });
    },
  };
  const act = useMemo<RowActions>(() => ({ click: (e, i) => acts.current.click(e, i), play: (i) => acts.current.play(i), menu: (e, i) => acts.current.menu(e, i) }), []);

  const menuItems = (t: Track, i: number): MenuItem[] => {
    const ids = selected.has(t.id) && selected.size > 1 ? [...selected] : [t.id];
    const many = ids.length > 1;
    const p = usePlayer.getState();
    return [
      { label: many ? `Play ${ids.length} tracks` : "Play", icon: <Play className="h-4 w-4" />, onClick: () => (many ? p.playTracks(ids) : onPlay(i)) },
      { label: "Play next", icon: <ListStart className="h-4 w-4" />, onClick: () => p.enqueue(ids, true) },
      { label: "Add to queue", icon: <ListEnd className="h-4 w-4" />, onClick: () => p.enqueue(ids) },
      { label: "Add to playlist…", icon: <ListPlus className="h-4 w-4" />, onClick: () => useUi.setState({ dialog: { kind: "addToPlaylist", trackIds: ids } }) },
      ...(t.source === "local" && !many ? [{ label: "Start a radio from this song", icon: <Radio className="h-4 w-4" />, onClick: () => void p.startRadio(t.id) }] : []),
      ...(t.source === "local" ? [{ label: "Add to the mixer", icon: <Layers className="h-4 w-4" />, onClick: () => void import("../pages/Mix").then((m) => m.addToMix(ids)) }] : []),
      { divider: true, label: "" },
      { label: t.favourite ? "Remove from favourites" : "Add to favourites", icon: <Heart className="h-4 w-4" />, onClick: () => p.toggleFavourite(t.id) },
      ...(t.artistId ? [{ label: `Go to ${t.artist}`, icon: <User className="h-4 w-4" />, onClick: () => useUi.getState().go({ name: "library", tab: "tracks", artistId: t.artistId! }) }] : []),
      ...(t.source === "local" && !many ? [{ label: "Edit details…", icon: <Pencil className="h-4 w-4" />, onClick: () => useUi.setState({ dialog: { kind: "editTrack", trackId: t.id } }) }] : []),
      ...(t.scPermalink ? [{ label: "Open on SoundCloud", icon: <ExternalLink className="h-4 w-4" />, onClick: () => openUrl(t.scPermalink!) }] : []),
      ...(props.extraMenu ? [{ divider: true, label: "" }, ...props.extraMenu(t, i, ids)] : []),
    ];
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col" onKeyDown={(e) => {
      if (e.key === "a" && (e.ctrlKey || e.metaKey) && props.getAllIds) { e.preventDefault(); props.getAllIds().then((ids) => setSelected(new Set(ids))); }
      if (e.key === "Escape") setSelected(new Set());
    }} tabIndex={-1}>
      <div className="grid shrink-0 items-center gap-3 border-b border-white/[0.06] px-3 pb-2 text-[11.5px] font-medium uppercase tracking-wider text-white/60" style={{ gridTemplateColumns: grid }}>
        {columns.map((c) => {
          const sorted = !!c.sort && props.sort?.key === c.sort;
          return (<button key={c.key} disabled={!c.sort || !props.onSort} onClick={() => c.sort && props.onSort?.(c.sort)} className={`truncate text-left ${c.sort && props.onSort ? "hover:text-white/80" : "cursor-default"} ${sorted ? "text-accent2" : ""}`}>
            {c.label}{sorted ? (props.sort?.desc ? " ↓" : " ↑") : ""}
          </button>);
        })}
      </div>
      {selected.size > 1 && (
        <div className="mt-2 flex items-center gap-2 rounded-xl bg-accent/10 px-3 py-2 text-[12.5px]">
          <span className="font-medium">{selected.size} selected</span>
          <div className="flex-1" />
          <button className="chip" onClick={() => usePlayer.getState().playTracks([...selected])}><Play className="h-3 w-3" /> Play</button>
          <button className="chip" onClick={() => usePlayer.getState().enqueue([...selected])}><ListEnd className="h-3 w-3" /> Queue</button>
          <button className="chip" onClick={() => useUi.setState({ dialog: { kind: "addToPlaylist", trackIds: [...selected] } })}><ListPlus className="h-3 w-3" /> Playlist</button>
          <button className="chip" onClick={() => useUi.setState({ dialog: { kind: "newPlaylist", trackIds: [...selected] } })}>New playlist</button>
          <button className="chip" onClick={() => setSelected(new Set())}>Clear</button>
        </div>
      )}
      <div ref={parentRef} className={props.scrollElement ? "" : "min-h-0 flex-1 overflow-y-auto"}>
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {items.map((it) => {
            const t = getRow(it.index);
            return (
              <Row key={it.key} t={t} index={it.index} start={it.start} height={rowH} grid={grid} columns={columns} selected={!!t && selected.has(t.id)} on={act} />
            );
          })}
        </div>
      </div>
      <ContextMenu at={menu} items={menu ? menuItems(menu.t, menu.i) : []} onClose={() => setMenu(null)} />
    </div>
  );
}

/** Paged loader for TrackList backed by a TrackQuery. */
export function usePagedTracks(fetchPage: (offset: number, limit: number) => Promise<{ total: number; rows: Track[] }>, deps: unknown[]) {
  const [total, setTotal] = useState(0);
  const [rows, setRows] = useState<Map<number, Track>>(new Map());
  const [loading, setLoading] = useState(true);
  const inflight = useRef(new Set<number>());
  const gen = useRef(0);

  useEffect(() => {
    const g = ++gen.current;
    inflight.current.clear();
    setLoading(true);
    fetchPage(0, 200).then((p) => {
      if (g !== gen.current) return;
      setTotal(p.total);
      setRows(new Map(p.rows.map((r, i) => [i, r])));
      setLoading(false);
    }).catch(() => setLoading(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);

  const needRange = (start: number, end: number) => {
    const page = Math.floor(start / 200) * 200;
    for (let off = page; off < end; off += 200) {
      if (inflight.current.has(off)) continue;
      inflight.current.add(off);
      const g = gen.current;
      fetchPage(off, 200).then((p) => {
        if (g !== gen.current) return;
        setRows((m) => {
          const n = new Map(m);
          p.rows.forEach((r, i) => n.set(off + i, r));
          // Keep only the pages around what's on screen; the rest load again when scrolled to.
          if (n.size > 1200) for (const k of n.keys()) if (Math.abs(k - off) > 600) { n.delete(k); inflight.current.delete(Math.floor(k / 200) * 200); }
          return n;
        });
      });
    }
  };
  return { total, rows, loading, getRow: (i: number) => rows.get(i), needRange };
}
