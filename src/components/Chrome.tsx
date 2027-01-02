// Window title bar and navigation sidebar.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Clock, Download, Gamepad2, Home, Library, Minus, PictureInPicture2, Plus, Radio, Search, Settings, SlidersHorizontal, Square, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { api, isTauri, type Playlist } from "../lib/api";
import { count } from "../lib/format";
import { hubOf, hubs, onTab, type Hub } from "../lib/hubs";
import { useUi } from "../store/ui";
import { useUpdates } from "../store/updates";
import { period, toUnix, tzOffsetMin } from "../lib/periods";
import { Avatar, DEFAULT_PROFILE } from "../pages/Profile";
import { Artwork } from "./ui";

export function TitleBar() {
  const { search, route, go, gaming, setGaming, settings } = useUi();
  const [focus, setFocus] = useState(false);
  const [suggest, setSuggest] = useState<string[]>([]);
  useEffect(() => {
    if (!focus || search.trim().length < 2) { setSuggest([]); return; }
    const id = window.setTimeout(() => api.searchSuggest(search).then(setSuggest).catch(() => setSuggest([])), 120);
    return () => window.clearTimeout(id);
  }, [search, focus]);
  const searchEverywhere = (q: string) => {
    const t = q.trim();
    if (!t) return;
    useUi.setState({ search: t });
    const h = [t, ...settings.searchHistory.filter((x) => x.toLowerCase() !== t.toLowerCase())].slice(0, 20);
    useUi.getState().setSetting("searchHistory", h);
    go({ name: "search", q: t });
    setFocus(false);
  };
  const ref = useRef<HTMLInputElement>(null);
  const win = isTauri ? getCurrentWindow() : null;

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        ref.current?.focus();
        ref.current?.select();
      }
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);

  return (
    <header className="drag relative z-30 flex h-14 shrink-0 items-center gap-4 pl-5 pr-2" onDoubleClick={() => win?.toggleMaximize()}>
      <div className="flex w-[212px] items-center gap-2.5">
        <Logo />
        <span className="font-display text-[15px] font-semibold tracking-tight text-white/90">Humble<span className="grad-text">BountyHunter</span></span>
      </div>
      <div className="no-drag relative w-full max-w-[520px]">
        <Search className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-white/60" />
        <input
          ref={ref}
          value={search}
          onChange={(e) => {
            useUi.setState({ search: e.target.value });
            if (route.name !== "library" && route.name !== "soundcloud" && route.name !== "search") go({ name: "library", tab: "tracks" });
          }}
          onFocus={() => setFocus(true)}
          onBlur={() => window.setTimeout(() => setFocus(false), 150)}
          onKeyDown={(e) => {
            if (e.key === "Escape") useUi.setState({ search: "" });
            if (e.key === "Enter") searchEverywhere(search);
          }}
          placeholder="Search your music"
          className="input h-9 rounded-full pl-10 pr-16 text-[13px]"
          aria-label="Search"
        />
        <button className="no-drag absolute right-2 top-1/2 flex -translate-y-1/2 items-center gap-1 rounded-full border border-white/10 bg-white/[0.04] px-2 py-0.5 text-[11.5px] text-white/65 hover:text-white/70" title="Command palette: jump anywhere, run any action" onClick={() => window.dispatchEvent(new Event("open-command-palette"))}>Ctrl K</button>
        {focus && (search.trim().length > 1 || settings.searchHistory.length > 0) && route.name !== "search" && (
          <div className="glass-strong absolute left-0 right-0 top-11 z-50 overflow-hidden rounded-2xl border border-white/[0.08] p-1.5 shadow-2xl">
            {search.trim().length > 1 && (
              <button className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left text-[13px] hover:bg-white/[0.06]" onMouseDown={() => searchEverywhere(search)}>
                <Search className="h-3.5 w-3.5 text-accent2" /> Search all sources for “{search.trim()}”
              </button>
            )}
            {suggest.map((x) => (
              <button key={x} className="flex w-full items-center gap-2 rounded-xl px-3 py-1.5 text-left text-[12.5px] text-white/75 hover:bg-white/[0.06]" onMouseDown={() => searchEverywhere(x)}>{x}</button>
            ))}
            {!search.trim() && settings.searchHistory.slice(0, 6).map((x) => (
              <button key={x} className="flex w-full items-center gap-2 rounded-xl px-3 py-1.5 text-left text-[12.5px] text-white/60 hover:bg-white/[0.06]" onMouseDown={() => searchEverywhere(x)}>
                <Clock className="h-3.5 w-3.5 text-white/60" /> {x}
              </button>
            ))}
            {!search.trim() && settings.searchHistory.length > 0 && (
              <button className="w-full rounded-xl px-3 py-1.5 text-left text-[11.5px] text-white/60 hover:bg-white/[0.06]" onMouseDown={() => useUi.getState().setSetting("searchHistory", [])}>Clear search history</button>
            )}
          </div>
        )}
      </div>
      <div className="flex-1" />
      <div className="no-drag flex items-center gap-1">
        <button className="mr-1 flex items-center gap-2 rounded-full py-1 pl-1 pr-3 transition hover:bg-white/[0.06]" onClick={() => go({ name: "profile" })} title="Your profile">
          <Avatar profile={{ ...DEFAULT_PROFILE, ...settings.profile }} size={28} />
          <span className="max-w-[120px] truncate text-[12.5px] font-medium text-white/80">{settings.profile?.name || "Set up profile"}</span>
        </button>
        <UpdateChip />
        <button
          className={`chip h-8 ${gaming ? "chip-on" : ""}`}
          onClick={() => setGaming(!gaming)}
          title="Gaming Mode: background playback, global shortcuts, low CPU"
        >
          <Gamepad2 className="h-3.5 w-3.5" /> Gaming Mode
        </button>
        <button className="icon-btn" title="Mini player" onClick={() => api.miniOpen(settings.miniOnTop)}><PictureInPicture2 className="h-4 w-4" /></button>
        <div className="mx-1 h-5 w-px bg-white/10" />
        <button className="icon-btn rounded-lg" aria-label="Minimise" onClick={() => win?.minimize()}><Minus className="h-4 w-4" /></button>
        <button className="icon-btn rounded-lg" aria-label="Maximise" onClick={() => win?.toggleMaximize()}><Square className="h-3.5 w-3.5" /></button>
        <button className="icon-btn rounded-lg hover:!bg-rose-500/80" aria-label="Close" onClick={() => win?.close()}><X className="h-4 w-4" /></button>
      </div>
    </header>
  );
}

/** Shown only when a newer signed release is waiting; opens Settings → About to install it. */
function UpdateChip() {
  const { status, version } = useUpdates();
  const go = useUi((s) => s.go);
  if (status !== "available" && status !== "downloading" && status !== "installing") return null;
  return (
    <button className="chip chip-on h-8" title="A new version is ready to install" onClick={() => go({ name: "settings", section: "about" })}>
      <Download className="h-3.5 w-3.5" /> {status === "available" ? `Update to ${version}` : "Updating…"}
    </button>
  );
}

/** The app mark: a retro sunset in a hunter's reticle over a neon skyline (HumbleBountyHunter). */
export function Logo({ size = 26 }: { size?: number; tile?: boolean }) {
  const p = useId().replace(/:/g, "");
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden>
      <defs><linearGradient id={`${p}n`} x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#0b0821"/><stop offset=".5" stopColor="#2a0d4c"/><stop offset=".85" stopColor="#7a1a6e"/><stop offset="1" stopColor="#33093f"/></linearGradient><linearGradient id={`${p}s`} x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#ffe56b"/><stop offset=".45" stopColor="#ff9442"/><stop offset=".8" stopColor="#ff4d7a"/><stop offset="1" stopColor="#eb2a9e"/></linearGradient><mask id={`${p}m`}><rect width="32" height="32" fill="#fff"/><rect x="0" y="18.28" width="32" height="0.19" fill="#000"/><rect x="0" y="19.22" width="32" height="0.28" fill="#000"/><rect x="0" y="20.22" width="32" height="0.41" fill="#000"/><rect x="0" y="21.34" width="32" height="0.56" fill="#000"/><rect x="0" y="22.66" width="32" height="0.75" fill="#000"/></mask></defs><rect width="32" height="32" rx="7" fill={`url(#${p}n)`}/><circle cx="16.00" cy="17.97" r="8.44" fill={`url(#${p}s)`} mask={`url(#${p}m)`}/><path d="M26.88 19.59A11.00 11.00 0 0 1 17.63 28.85M14.37 28.85A11.00 11.00 0 0 1 5.12 19.59M5.12 16.34A11.00 11.00 0 0 1 14.37 7.09M17.63 7.09A11.00 11.00 0 0 1 26.88 16.34M27.94 17.97L29.88 17.97M16.00 29.91L16.00 31.84M4.06 17.97L2.12 17.97M16.00 6.03L16.00 4.09" fill="none" stroke="#5ee6ff" strokeWidth="1.35" strokeLinecap="round"/><g fill="#12052a"><rect x="0.84" y="27.59" width="1.42" height="4.66"/><rect x="2.45" y="26.25" width="1.42" height="6.00"/><rect x="4.05" y="26.98" width="1.42" height="5.27"/><rect x="5.66" y="25.16" width="1.42" height="7.09"/><rect x="7.26" y="23.45" width="1.42" height="8.80"/><rect x="8.87" y="25.64" width="1.42" height="6.61"/><rect x="10.48" y="24.30" width="1.42" height="7.95"/><rect x="12.08" y="22.48" width="1.42" height="9.78"/><rect x="13.69" y="23.94" width="1.42" height="8.31"/><rect x="15.29" y="21.62" width="1.42" height="10.63"/><rect x="16.90" y="23.08" width="1.42" height="9.17"/><rect x="18.50" y="24.67" width="1.42" height="7.58"/><rect x="20.11" y="22.84" width="1.42" height="9.41"/><rect x="21.71" y="24.91" width="1.42" height="7.34"/><rect x="23.32" y="26.01" width="1.42" height="6.24"/><rect x="24.92" y="24.18" width="1.42" height="8.07"/><rect x="26.53" y="26.62" width="1.42" height="5.63"/><rect x="28.13" y="25.64" width="1.42" height="6.61"/><rect x="29.74" y="27.35" width="1.42" height="4.90"/></g>
    </svg>
  );
}

const ICONS: Record<Hub["id"], typeof Home> = { home: Home, search: Search, library: Library, spotify: Radio, sound: SlidersHorizontal, settings: Settings };

function useHubs() {
  const appMode = useUi((s) => s.settings.appMode);
  const tiktokImport = useUi((s) => s.settings.tiktokImport);
  const soundcloud = useUi((s) => s.soundcloud);
  const route = useUi((s) => s.route);
  const list = hubs({ appMode, tiktokImport }, soundcloud);
  return { list, hub: hubOf(route, list), route };
}

/** True when last week's Wrapped is ready and hasn't been opened. */
function useWrappedReady(): boolean {
  const [ready, setReady] = useState(false);
  const seen = useUi((s) => s.settings.wrappedSeen);
  useEffect(() => {
    const p = period("week", 1);
    if (seen === p.key) { setReady(false); return; }
    api.listeningSummary(toUnix(p.start), toUnix(p.end), tzOffsetMin()).then((s) => setReady(s.plays > 0)).catch(() => {});
  }, [seen]);
  return ready;
}

/** The pages inside the current place, as tabs along the top. */
export function HubTabs() {
  const { hub, route } = useHubs();
  const go = useUi((s) => s.go);
  const ready = useWrappedReady();
  if (!hub || hub.tabs.length < 2) return null;
  return (
    <div className="flex shrink-0 gap-6 border-b border-white/[0.07] px-8 pt-3" role="tablist" aria-label={hub.label}>
      {hub.tabs.map((t) => {
        const on = onTab(t, route);
        return (
          <button key={t.label} role="tab" aria-selected={on} onClick={() => go(t.route)}
            className={`relative -mb-px flex h-10 items-center gap-2 border-b-2 text-[13.5px] font-medium transition-colors ${on ? "border-accent2 text-white" : "border-transparent text-white/60 hover:text-white"}`}>
            {t.label}
            {t.route.name === "wrapped" && ready && <span className="h-1.5 w-1.5 rounded-full bg-accent2" aria-label="New Wrapped ready" />}
          </button>
        );
      })}
    </div>
  );
}

export function Sidebar() {
  const { list, hub, route } = useHubs();
  const { go, libraryVersion } = useUi();
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const ready = useWrappedReady();
  // Each place reopens on the page you last had open there.
  const last = useRef<Partial<Record<Hub["id"], Hub["tabs"][number]["route"]>>>({});
  useEffect(() => { if (hub) last.current[hub.id] = route; }, [hub?.id, route]);

  useEffect(() => {
    api.playlists().then(setPlaylists).catch(() => {});
  }, [libraryVersion]);

  return (
    <nav className="flex w-[232px] shrink-0 flex-col gap-0.5 overflow-hidden px-3 pb-3" aria-label="Main">
      {list.map((h) => {
        const Icon = ICONS[h.id];
        const on = hub?.id === h.id && route.name !== "playlist";
        return (
          <button
            key={h.id}
            onClick={() => go(hub?.id === h.id || h.id === "home" ? h.tabs[0].route : last.current[h.id] ?? h.tabs[0].route)}
            className={`group relative flex h-11 items-center gap-3 rounded-xl px-3 text-[14px] font-medium transition-colors ${on ? "bg-white/[0.08] text-white" : "text-white/70 hover:bg-white/[0.05] hover:text-white"}`}
            aria-current={on ? "page" : undefined}
          >
            {on && <span className="absolute left-0 top-3 h-5 w-[3px] rounded-full bg-gradient-to-b from-accent to-accent2" />}
            <Icon className={`h-[18px] w-[18px] ${on ? "text-accent2" : ""}`} />
            {h.label}
            {h.id === "home" && ready && <span className="ml-auto h-1.5 w-1.5 rounded-full bg-accent2" aria-label="New Wrapped ready" />}
          </button>
        );
      })}
      <div className="mb-1.5 mt-6 flex items-center justify-between pl-3 pr-1">
        <span className="label">Playlists</span>
        <button className="icon-btn h-7 w-7" title="New playlist" aria-label="New playlist" onClick={() => useUi.setState({ dialog: { kind: "newPlaylist" } })}><Plus className="h-4 w-4" /></button>
      </div>
      <div className="-mx-1 flex-1 space-y-0.5 overflow-y-auto px-1">
        {playlists.map((p) => {
          const on = route.name === "playlist" && route.id === p.id;
          return (
            <button key={p.id} onClick={() => go({ name: "playlist", id: p.id })} aria-current={on ? "page" : undefined}
              className={`flex w-full items-center gap-3 rounded-xl px-2 py-1.5 text-left transition-colors ${on ? "bg-white/[0.08]" : "hover:bg-white/[0.05]"}`}>
              <Artwork src={p.artworks[0]} title={p.name} size={38} rounded="rounded-lg" />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[13px] font-medium text-white/90">{p.name}</span>
                <span className="block text-[11.5px] text-white/60">{count(p.trackCount, "song")}</span>
              </span>
            </button>
          );
        })}
        {!playlists.length && <p className="px-3 text-[12px] leading-relaxed text-white/60">Right-click any song to start a playlist.</p>}
      </div>
    </nav>
  );
}
