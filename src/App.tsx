import { AnimatePresence, motion } from "framer-motion";
import { useEffect } from "react";
import { api, on } from "./lib/api";
import { usePlayer } from "./store/player";
import { useUi } from "./store/ui";
import { Sidebar, TitleBar } from "./components/Chrome";
import { PlayerBar } from "./components/PlayerBar";
import { Dialogs, MiniPlayer, QueuePanel } from "./components/Overlays";
import { Toasts } from "./components/ui";
import { HomePage } from "./pages/Home";
import { DiscoverPage } from "./pages/Discover";
import { SearchPage } from "./pages/Search";
import { TikTokPage } from "./pages/TikTok";
import { FavouritesPage, LibraryPage, PlaylistPage, PlaylistsPage, RecentPage } from "./pages/Library";
import { EqualizerPage, NowPlayingPage } from "./pages/NowPlaying";
import { SettingsPage } from "./pages/Settings";
import { SoundCloudPage } from "./pages/SoundCloud";
import { allPacks, ViralAudioPage } from "./pages/ViralAudio";
import { registerPackHooks } from "./lib/packs";
import { toast } from "./store/ui";

function useKeyboard() {
  useEffect(() => {
    // Playlist-linked Audio Packs (applied when that playlist plays, undone when you leave it).
    // Watched folders: new/removed music appears without a rescan.
    const un = on<{ added: string[]; updated: number; moved: number; removed: number }>("library-changed", (c) => {
      useUi.getState().bumpLibrary();
      const parts = [
        c.added.length ? (c.added.length === 1 ? `Added “${c.added[0]}”` : `Added ${c.added.length} songs`) : null,
        c.removed ? `removed ${c.removed}` : null,
      ].filter(Boolean);
      if (parts.length) toast(parts.join(", "), "success", 3500);
    });
    registerPackHooks({
      getParams: () => usePlayer.getState().params,
      setParams: (p) => usePlayer.getState().setParams(p),
      linkFor: (id) => {
        const packId = useUi.getState().settings.playlistPacks[String(id)];
        return packId ? allPacks().find((p) => p.id === packId) ?? null : null;
      },
      notify: (m) => toast(m, "info", 2500),
    });
    return () => { un.then((f) => f()); };
  }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement;
      if (el.closest("input, textarea, select, [contenteditable]") && e.key !== "Escape") return;
      const p = usePlayer.getState();
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      switch (e.key) {
        case " ": e.preventDefault(); p.toggle(); break;
        case "ArrowRight": e.shiftKey ? p.next() : p.seekBy(5); break;
        case "ArrowLeft": e.shiftKey ? p.previous() : p.seekBy(-5); break;
        case "ArrowUp": e.preventDefault(); p.setParams({ volume: Math.min(1, p.params.volume + 0.05), muted: false }); break;
        case "ArrowDown": e.preventDefault(); p.setParams({ volume: Math.max(0, p.params.volume - 0.05) }); break;
        case "]": p.speedStep(true); break;
        case "[": p.speedStep(false); break;
        case "0": p.setParams({ speed: 1 }); break;
        case "m": case "M": p.setParams({ muted: !p.params.muted }); break;
        case "s": case "S": p.toggleShuffle(); break;
        case "r": case "R": p.cycleRepeat(); break;
        case "q": case "Q": useUi.setState((s) => ({ queueOpen: !s.queueOpen })); break;
        case "Escape": useUi.setState({ queueOpen: false }); break;
        case "Backspace": useUi.getState().back(); break;
      }
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
}

function Page() {
  const route = useUi((s) => s.route);
  switch (route.name) {
    case "home": return <HomePage />;
    case "discover": return <DiscoverPage />;
    case "library": return <LibraryPage />;
    case "soundcloud": return <SoundCloudPage />;
    case "playlists": return <PlaylistsPage />;
    case "playlist": return <PlaylistPage id={route.id} />;
    case "favourites": return <FavouritesPage />;
    case "recent": return <RecentPage />;
    case "equalizer": return <EqualizerPage />;
    case "viral": return <ViralAudioPage />;
    case "search": return <SearchPage initial={route.q} />;
    case "tiktok": return <TikTokPage />;
    case "settings": return <SettingsPage />;
    case "nowplaying": return <NowPlayingPage />;
  }
}

function MainApp() {
  const route = useUi((s) => s.route);
  const fullHeight = ["library", "playlist", "favourites", "settings", "recent", "equalizer", "soundcloud", "viral", "search", "discover", "tiktok"].includes(route.name);
  useKeyboard();
  useEffect(() => {
    (async () => {
      await useUi.getState().loadSettings();
      await usePlayer.getState().init();
      if (useUi.getState().settings.autoScan) api.rescan(false).catch(() => {});
    })();
    const u = on<boolean>("gaming-changed", (g) => {
      useUi.setState({ gaming: g });
      document.documentElement.dataset.animations = g || !useUi.getState().settings.animations ? "off" : "on";
    });
    return () => { u.then((f) => f()); };
  }, []);

  return (
    <div className="relative flex h-full flex-col overflow-hidden bg-[radial-gradient(1200px_600px_at_15%_-10%,rgb(var(--accent)/0.14),transparent_60%),radial-gradient(900px_500px_at_100%_0%,rgb(var(--accent2)/0.08),transparent_55%)]">
      <TitleBar />
      <div className="relative flex min-h-0 flex-1">
        <Sidebar />
        <main className="glass relative mb-3 mr-3 min-w-0 flex-1 overflow-hidden rounded-[26px]">
          <AnimatePresence mode="wait">
            <motion.div
              key={JSON.stringify(route)}
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.16, ease: "easeOut" }}
              className={`h-full px-8 pt-7 ${fullHeight ? "flex flex-col pb-4" : "overflow-y-auto pb-10"}`}
            >
              <Page />
            </motion.div>
          </AnimatePresence>
          <QueuePanel />
        </main>
      </div>
      <PlayerBar />
      <Dialogs />
      <Toasts />
    </div>
  );
}

export default function App() {
  return window.location.hash === "#mini" ? <MiniPlayer /> : <MainApp />;
}
