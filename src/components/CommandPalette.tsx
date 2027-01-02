import { appKey } from "../lib/platform";
import { AnimatePresence, motion } from "framer-motion";
import { ArrowRight, Command, Moon, Music2, Play, Search, Zap } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, type Playlist, type Track } from "../lib/api";
import { fmtTime } from "../lib/format";
import { usePlayer } from "../store/player";
import { useSleep } from "../store/sleep";
import { useUi, type Route } from "../store/ui";
import { Artwork } from "./ui";

type Item = { id: string; group: "Actions" | "Go to" | "Songs" | "Playlists"; label: string; hint?: string; icon?: ReactNode; keywords?: string; run: () => void };

const PAGES: [string, Route, string?][] = [
  ["Home", { name: "home" }],
  ["Now Playing", { name: "nowplaying" }, "lyrics visualiser"],
  ["Discover", { name: "discover" }, "jamendo new"],
  ["Songs", { name: "library", tab: "tracks" }, "songs tracks"],
  ["Artists", { name: "library", tab: "artists" }],
  ["Albums", { name: "library", tab: "albums" }],
  ["Playlists", { name: "playlists" }],
  ["Favourites", { name: "favourites" }, "liked hearts"],
  ["History", { name: "recent" }, "recently played"],
  ["Tidy up", { name: "tidy" }, "duplicates copies merge fix names genre cover library"],
  ["Viral Audio", { name: "viral" }, "audio packs presets tiktok slowed reverb"],
  ["Get Music", { name: "getmusic" }, "download convert organise flac mp3 free"],
  ["Spotify", { name: "spotify" }, "premium connect"],
  ["Equalizer", { name: "equalizer" }, "eq bass treble"],
  ["Wrapped", { name: "wrapped" }, "stats minutes"],
  ["TikTok Favourites", { name: "tiktok" }],
  ["Profile", { name: "profile" }],
  ["Settings · Audio", { name: "settings", section: "audio" }, "normalisation loudness device output diagnostics"],
  ["Settings · Appearance", { name: "settings", section: "appearance" }, "theme accent background"],
  ["Settings · Library", { name: "settings", section: "library" }, "folders backups"],
];

function score(q: string, text: string): number {
  if (!q) return 1;
  const t = text.toLowerCase();
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  let s = 0;
  for (const w of words) {
    const i = t.indexOf(w);
    if (i < 0) return 0;
    s += i === 0 ? 3 : t[i - 1] === " " ? 2 : 1;
  }
  return s;
}

/** Ctrl+K: jump anywhere, run any action, or play any song without touching the mouse. */
export function CommandPalette() {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const [songs, setSongs] = useState<Track[]>([]);
  const [lists, setLists] = useState<Playlist[]>([]);
  const input = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", k);
    const openIt = () => setOpen(true);
    window.addEventListener("open-command-palette", openIt);
    return () => { window.removeEventListener("keydown", k); window.removeEventListener("open-command-palette", openIt); };
  }, []);
  useEffect(() => {
    if (!open) return;
    setQ("");
    setSel(0);
    setSongs([]);
    api.playlists().then(setLists).catch(() => {});
    window.setTimeout(() => input.current?.focus(), 10);
  }, [open]);
  useEffect(() => {
    if (!open || q.trim().length < 2) { setSongs([]); return; }
    let alive = true;
    const id = window.setTimeout(() => {
      api.tracks({ search: q.trim(), limit: 6, offset: 0 }).then((r) => alive && setSongs(r.rows)).catch(() => {});
    }, 120);
    return () => { alive = false; window.clearTimeout(id); };
  }, [q, open]);

  const items = useMemo<Item[]>(() => {
    if (!open) return [];
    const p = usePlayer.getState();
    const ui = useUi.getState();
    const close = () => setOpen(false);
    const act = (id: string, label: string, run: () => void, extra: Partial<Item> = {}): Item => ({ id, group: "Actions", label, run: () => { run(); close(); }, ...extra });
    const actions: Item[] = [
      act("toggle", p.status.state === "playing" ? "Pause" : "Play", () => p.toggle(), { hint: "Space", icon: <Play className="h-4 w-4" /> }),
      act("next", "Next song", () => p.next(), { hint: "Shift →" }),
      act("prev", "Previous song", () => p.previous(), { hint: "Shift ←" }),
      act("shuffle", p.shuffle ? "Turn shuffle off" : "Turn shuffle on", () => p.toggleShuffle(), { hint: "S" }),
      act("repeat", "Change repeat mode", () => p.cycleRepeat(), { hint: "R" }),
      act("orig", p.params.bypass ? "Back to my sound" : "Compare with Original Audio", () => p.setParams({ bypass: !p.params.bypass }), { keywords: "bypass a/b original", icon: <Zap className="h-4 w-4" /> }),
      act("pitch", p.params.preservePitch ? "Let pitch follow speed (vinyl)" : "Preserve pitch when changing speed", () => p.setParams({ preservePitch: !p.params.preservePitch }), { keywords: "pitch vinyl nightcore slowed" }),
      ...[0.8, 0.85, 0.9, 1, 1.15, 1.25].map((v) => act(`speed${v}`, `Speed ${v.toFixed(2)}x`, () => p.setParams({ speed: v }), { keywords: v < 1 ? "slowed slow speed" : v > 1 ? "sped up fast nightcore speed" : "normal speed reset", hint: v === 1 ? "0" : undefined })),
      ...([15, 30, 45, 60, 90] as const).map((m) => act(`sleep${m}`, `Sleep timer: ${m} minutes`, () => useSleep.getState().set(m), { keywords: "sleep timer stop night", icon: <Moon className="h-4 w-4" /> })),
      act("sleeptrack", "Sleep timer: stop after this song", () => useSleep.getState().set("track"), { keywords: "sleep timer end", icon: <Moon className="h-4 w-4" /> }),
      ...(useSleep.getState().endsAt || useSleep.getState().afterTrack ? [act("sleepoff", "Cancel sleep timer", () => useSleep.getState().set(null), { icon: <Moon className="h-4 w-4" /> })] : []),
      act("gaming", ui.gaming ? "Turn Gaming Mode off" : "Turn Gaming Mode on", () => ui.setGaming(!ui.gaming), { keywords: "game performance" }),
      act("mini", "Open the mini player", () => api.miniOpen(true), { keywords: "compact always on top" }),
      act("queue", "Show the queue", () => useUi.setState({ queueOpen: true }), { hint: "Q" }),
      ...(p.current
        ? [
            act("fav", p.current.favourite ? "Remove song from favourites" : "Add song to favourites", () => p.toggleFavourite(p.current!.id), { keywords: "like heart" }),
            act("addpl", "Add song to a playlist…", () => useUi.setState({ dialog: { kind: "addToPlaylist", trackIds: [p.current!.id] } })),
            act("lyrics", "Show lyrics", () => { ui.setSetting("npPanel", "lyrics"); ui.go({ name: "nowplaying" }); }, { keywords: "words karaoke lrc" }),
          ]
        : []),
    ];
    const pages: Item[] = PAGES.map(([label, route, kw]) => ({ id: `go-${label}`, group: "Go to", label, keywords: kw, icon: <ArrowRight className="h-4 w-4" />, run: () => { ui.go(route); close(); } }));
    const songItems: Item[] = songs.map((t) => ({
      id: `song-${t.id}`,
      group: "Songs",
      label: t.title,
      hint: `${t.artist ?? "Unknown artist"} · ${fmtTime(t.duration)}`,
      icon: <Artwork src={t.artwork} title={t.album ?? t.title} size={28} rounded="rounded-md" />,
      run: () => { p.playTracks(songs.map((x) => x.id), songs.indexOf(t)); close(); },
    }));
    const listItems: Item[] = lists.map((l) => ({ id: `pl-${l.id}`, group: "Playlists", label: l.name, keywords: "playlist", icon: <Music2 className="h-4 w-4" />, run: () => { ui.go({ name: "playlist", id: l.id }); close(); } }));
    const query = q.trim();
    const ranked = [...actions, ...pages, ...listItems]
      .map((it) => ({ it, s: score(query, `${it.label} ${it.keywords ?? ""}`) }))
      .filter((x) => x.s > 0)
      .sort((a, b) => b.s - a.s)
      .map((x) => x.it);
    const limited = query ? ranked.slice(0, 9) : [...actions.slice(0, 6), ...pages.slice(0, 6)];
    // Songs first when searching for music.
    return query ? [...songItems, ...limited] : limited;
  }, [open, q, songs, lists]);

  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-k="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") { e.preventDefault(); setSel((s) => Math.min(items.length - 1, s + 1)); }
    else if (e.key === "ArrowUp") { e.preventDefault(); setSel((s) => Math.max(0, s - 1)); }
    else if (e.key === "Enter") { e.preventDefault(); items[sel]?.run(); }
    else if (e.key === "Escape") { e.preventDefault(); setOpen(false); }
  };

  let lastGroup = "";
  return (
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-0 z-[80] flex items-start justify-center bg-black/45 pt-[12vh] backdrop-blur-[2px]" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.12 }} onMouseDown={(e) => e.target === e.currentTarget && setOpen(false)}>
          <motion.div role="dialog" aria-label="Command palette" className="glass-strong w-[640px] overflow-hidden rounded-2xl border border-white/10 shadow-[0_40px_120px_-30px_rgba(0,0,0,0.9)]" initial={{ y: -10, scale: 0.98 }} animate={{ y: 0, scale: 1 }} exit={{ y: -8, scale: 0.98 }} transition={{ type: "spring", stiffness: 500, damping: 36 }}>
            <div className="flex items-center gap-3 border-b border-white/[0.07] px-4">
              <Search className="h-4 w-4 text-white/65" />
              <input ref={input} value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={onKey} placeholder="Search songs, pages and actions…" className="h-14 w-full bg-transparent text-[15px] outline-none placeholder:text-white/60" aria-label="Command" />
              <kbd className="rounded-md border border-white/10 px-1.5 py-0.5 text-[11.5px] text-white/65">Esc</kbd>
            </div>
            <div ref={listRef} className="max-h-[56vh] overflow-y-auto p-2" role="listbox">
              {!items.length && <div className="px-3 py-8 text-center text-[13px] text-white/65">Nothing matches “{q}”.</div>}
              {items.map((it, i) => {
                const header = it.group !== lastGroup ? (lastGroup = it.group) : null;
                return (
                  <div key={it.id}>
                    {header && <div className="px-3 pb-1 pt-2.5 text-[11.5px] font-semibold uppercase tracking-wider text-white/60">{header}</div>}
                    <button data-k={i} role="option" aria-selected={i === sel} onMouseMove={() => setSel(i)} onClick={it.run} className={`flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left text-[13.5px] ${i === sel ? "bg-white/[0.08] text-white" : "text-white/75"}`}>
                      <span className="grid h-7 w-7 shrink-0 place-items-center text-white/70">{it.icon ?? <Command className="h-4 w-4" />}</span>
                      <span className="min-w-0 flex-1 truncate">{it.label}</span>
                      {it.hint && <span className="shrink-0 truncate text-[11.5px] text-white/60">{it.hint}</span>}
                    </button>
                  </div>
                );
              })}
            </div>
            <div className="flex items-center gap-4 border-t border-white/[0.07] px-4 py-2 text-[11.5px] text-white/60">
              <span><kbd className="font-sans">↑ ↓</kbd> move</span><span><kbd className="font-sans">↵</kbd> run</span><span className="ml-auto">{appKey("K")}</span>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
