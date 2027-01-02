import { lazy, Suspense, useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, isTauri, thumbSrc, on } from "./lib/api";
import { CommandPalette } from "./components/CommandPalette";
import { BUILTIN_PACKS, usePackUi } from "./lib/packs";
import { EQ_PRESETS, fmtSpeed } from "./lib/format";
import { usePlayer } from "./store/player";
import { useUpdates } from "./store/updates";
import { applyAppearance, artBackgroundOn, coverAccentOn, orbsOn, useUi, type Route } from "./store/ui";
import { accentsFrom } from "./lib/colour";
import { soundChosen } from "./lib/songSound";
import { HubTabs, Sidebar, TitleBar } from "./components/Chrome";
import { PlayerBar } from "./components/PlayerBar";
import { Dialogs, MiniPlayer, QueuePanel } from "./components/Overlays";
import { Toasts } from "./components/ui";
import { Glow } from "./components/Glow";
import { enableDragging, shortcutLabel } from "./lib/platform";
import { Scene } from "./components/Scene";
import { markLoop } from "./components/LoopClip";
import { Loader } from "./components/Loader";
import { Welcome } from "./components/Welcome";
import { savedLoader } from "./lib/theme";
import { useSpotify } from "./store/spotify";
import { HomePage } from "./pages/Home";
import { FavouritesPage, LibraryPage, PlaylistPage, PlaylistsPage, RecentPage } from "./pages/Library";
import { allPacks } from "./lib/applyPack";
// Less-visited pages load on first use, keeping startup light.
const ProfilePage = lazy(() => import("./pages/Profile").then((m) => ({ default: m.ProfilePage })));
const EqualizerPage = lazy(() => import("./pages/NowPlaying").then((m) => ({ default: m.EqualizerPage })));
const NowPlayingPage = lazy(() => import("./pages/NowPlaying").then((m) => ({ default: m.NowPlayingPage })));
const ViralAudioPage = lazy(() => import("./pages/ViralAudio").then((m) => ({ default: m.ViralAudioPage })));
const DiscoverPage = lazy(() => import("./pages/Discover").then((m) => ({ default: m.DiscoverPage })));
const SearchPage = lazy(() => import("./pages/Search").then((m) => ({ default: m.SearchPage })));
const MixPage = lazy(() => import("./pages/Mix").then((m) => ({ default: m.MixPage })));
const CommunityPage = lazy(() => import("./pages/Community").then((m) => ({ default: m.CommunityPage })));
const TikTokPage = lazy(() => import("./pages/TikTok").then((m) => ({ default: m.TikTokPage })));
const WrappedPage = lazy(() => import("./pages/Wrapped").then((m) => ({ default: m.WrappedPage })));
const SettingsPage = lazy(() => import("./pages/Settings").then((m) => ({ default: m.SettingsPage })));
const SpotifyPage = lazy(() => import("./pages/Spotify").then((m) => ({ default: m.SpotifyPage })));
const SpotifyBar = lazy(() => import("./pages/Spotify").then((m) => ({ default: m.SpotifyBar })));
const TidyPage = lazy(() => import("./pages/Tidy").then((m) => ({ default: m.TidyPage })));
const GetMusicPage = lazy(() => import("./pages/GetMusic").then((m) => ({ default: m.GetMusicPage })));
const SoundCloudPage = lazy(() => import("./pages/SoundCloud").then((m) => ({ default: m.SoundCloudPage })));
import { registerPackHooks } from "./lib/packs";
import { toast } from "./store/ui";

function useKeyboard() {
  useEffect(enableDragging, []);
  useEffect(() => {
    // Playlist-linked Audio Packs (applied when that playlist plays, undone when you leave it).
    // Phone remote: queue-aware commands run in this player so the queue stays right.
    const unRemote = on<{ action: string; value?: unknown }>("remote-command", async (c) => {
      const p = usePlayer.getState();
      switch (c.action) {
        case "toggle": p.toggle(); break;
        case "play": if (p.status.state !== "playing") p.toggle(); break;
        case "pause": if (p.status.state === "playing") p.toggle(); break;
        case "next": p.next(); break;
        case "previous": p.previous(); break;
        case "seek": p.seek(Number(c.value) || 0); break;
        case "playTracks": { const v = c.value as { ids: number[]; start: number }; if (v?.ids?.length) p.playTracks(v.ids, v.start ?? 0); break; }
        case "favourite": if (p.current) p.toggleFavourite(p.current.id); break;
        case "packApplied": usePackUi.setState({ packId: String(c.value), intensity: 1 }); soundChosen(); break;
      }
    });
    const unUp = on<{ name: string }>("remote-upload", (u) => toast(`Received “${u.name}” from your phone`, "success", 3500));
    const unPair = on("remote-paired", () => toast("Phone connected", "success"));
    const unRec = on<{ restoredFrom: string | null; startedFresh: boolean }>("library-recovered", (r) => {
      if (r.restoredFrom) toast("Your library was restored from a backup.", "success", 7000);
      else if (r.startedFresh) toast("Your library couldn't be opened, so HumbleBountyHunter started a new one. The old file was kept in the app-data folder.", "error", 12000);
      useUi.getState().bumpLibrary();
    });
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
        const { playlistPacks, playlistTweaks } = useUi.getState().settings;
        const pack = allPacks().find((p) => p.id === playlistPacks[String(id)]) ?? null;
        const tweak = playlistTweaks[String(id)] ?? {};
        const eq = typeof tweak.eq === "string" ? EQ_PRESETS[tweak.eq] : tweak.eq;
        if (!pack && !eq && tweak.speed == null) return null;
        const label = [pack?.name, tweak.speed != null && fmtSpeed(tweak.speed), eq && (typeof tweak.eq === "string" ? `${tweak.eq} EQ` : "saved EQ")].filter(Boolean).join(" · ");
        return { pack, eq, speed: tweak.speed, label };
      },
      notify: (m) => toast(m, "info", 2500),
      onLinked: (on) => { api.setSetting("playlistSoundOn", on).catch(() => {}); },
    });
    return () => { un.then((f) => f()); unRemote.then((f) => f()); unUp.then((f) => f()); unPair.then((f) => f()); unRec.then((f) => f()); };
  }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      // The way back from a theme that went wrong, whatever has the focus.
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key === "Backspace") {
        e.preventDefault();
        useUi.getState().setSetting("themeName", null);
        toast("Theme turned off", "info");
        return;
      }
      const el = e.target as HTMLElement;
      if (el.closest("input, textarea, select, [contenteditable]") && e.key !== "Escape") return;
      const p = usePlayer.getState();
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const sp = useSpotify.getState();
      if (sp.active) {
        if (e.key === " ") { e.preventDefault(); sp.toggle(); return; }
        if (e.shiftKey && e.key === "ArrowRight") { sp.next(); return; }
        if (e.shiftKey && e.key === "ArrowLeft") { sp.previous(); return; }
      }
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
        case "l": case "L": markLoop(); break;
        case "q": case "Q": useUi.setState((s) => ({ queueOpen: !s.queueOpen })); break;
        case "Escape": useUi.setState({ queueOpen: false }); break;
        case "Backspace": useUi.getState().back(); break;
      }
    };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, []);
}

/** Takes its route as a prop: a page must never turn into the next one while it is on screen. */
function Page({ route }: { route: Route }) {
  switch (route.name) {
    case "home": return <HomePage />;
    case "discover": return <DiscoverPage />;
    case "library": return <LibraryPage />;
    case "soundcloud": return <SoundCloudPage />;
    case "spotify": return <SpotifyPage />;
    case "getmusic": return <GetMusicPage />;
    case "playlists": return <PlaylistsPage />;
    case "tidy": return <TidyPage />;
    case "playlist": return <PlaylistPage id={route.id} />;
    case "favourites": return <FavouritesPage />;
    case "recent": return <RecentPage />;
    case "equalizer": return <EqualizerPage />;
    case "mix": return <MixPage />;
    case "community": return <CommunityPage />;
    case "viral": return <ViralAudioPage />;
    case "search": return <SearchPage initial={route.q} />;
    case "tiktok": return <TikTokPage />;
    case "wrapped": return <WrappedPage />;
    case "profile": return <ProfilePage />;
    case "settings": return <SettingsPage />;
    case "nowplaying": return <NowPlayingPage />;
  }
}

/** Once after updating to 0.7, and small notes worth showing once. */
function settleIn() {
  const ui = useUi.getState();
  const { settings: s, setSetting } = ui;
  if (!s.tuned07) {
    setSetting("tuned07", true);
    // Lighter glass and a smoother level, for people who already had the app set up.
    const done: string[] = [];
    if (s.glassBlur > 16) {
      setSetting("glassBlur", 16);
      done.push("lighter glass");
    }
    if (s.visualiserFps > 60) { setSetting("visualiserFps", 60); done.push("visualiser at 60 fps"); }
    if (!s.trayUnload && s.closeToTray) { setSetting("trayUnload", true); done.push("less memory in the tray"); }
    const p = usePlayer.getState();
    if (!p.params.normalize) { p.setParams({ normalize: true }); done.push("even volume between songs"); }
    // Album art behind a theme was chosen on purpose: keep it there.
    if (s.themeName && s.background === "artwork" && !s.themeTweaks.includes("background")) setSetting("themeTweaks", [...useUi.getState().settings.themeTweaks, "background"]);
    if (done.length && s.appMode) toast(`New in 0.7: ${done.join(", ")}. You can change any of it in Settings.`, "info", 9000);
  }
  if (!useUi.getState().settings.tuned08) {
    setSetting("tuned08", true);
    // The new look for everyone once. Lite mode keeps its plain background.
    const now = useUi.getState().settings;
    if (!orbsOn(now) && !now.liteMode) {
      setSetting("background", "orbs"); // counts as a choice on top of a theme, so its colours stay
      if (now.appMode) toast("New look: orbs in the colours of your music. Settings → Appearance → Background changes it back.", "info", 8000);
    }
  }
  // Shortcuts another program holds can't work here: say so once instead of failing silently.
  api.shortcuts().then((c) => {
    const taken = c.enabled ? Object.keys(c.errors ?? {}) : [];
    const note = taken.map((a) => shortcutLabel(c.bindings[a])).sort().join(", ");
    if (note && note !== useUi.getState().settings.shortcutNote) {
      toast(`${note} ${taken.length > 1 ? "are" : "is"} used by another app. Pick other keys in Settings → Gaming & shortcuts.`, "info", 9000);
    }
    if (note !== useUi.getState().settings.shortcutNote) setSetting("shortcutNote", note);
  }).catch(() => {});
}

function MainApp() {
  const route = useUi((s) => s.route);
  // A page that was just left is garbage: collect it once things settle, instead of letting the
  // heap grow with every visit (exposed by the WebView's start-up flags).
  useEffect(() => {
    const id = window.setTimeout(() => (window as { gc?: () => void }).gc?.(), 2500);
    return () => window.clearTimeout(id);
  }, [route]);
  const fullHeight = ["library", "playlist", "favourites", "settings", "recent", "equalizer", "soundcloud", "viral", "search", "discover", "tiktok", "wrapped", "profile", "spotify", "getmusic", "tidy", "mix", "community"].includes(route.name);
  useKeyboard();
  useEffect(() => {
    (async () => {
      try {
        await useUi.getState().loadSettings();
        const ui = useUi.getState();
        // People who already have music here aren't asked how they want to start.
        if (!ui.settings.appMode && (await api.folders()).some((f) => !/[\\/]Starter Collection$/.test(f.path))) ui.setSetting("appMode", "files");
        else if (ui.settings.appMode === "spotify") ui.go({ name: "spotify" });
        await usePlayer.getState().init();
        api.scStatus().then((x) => useUi.setState({ soundcloud: x.hasCredentials })).catch(() => {});
        settleIn();
      } finally {
        useUi.setState({ ready: true });
      }
      if (useUi.getState().settings.autoScan) api.rescan(false).catch(() => {});
      // Quietly look for a signed update once things have settled.
      if (useUi.getState().settings.autoUpdate) window.setTimeout(() => useUpdates.getState().check(true), 8000);
    })();
    const u = on<boolean>("gaming-changed", (g) => {
      useUi.setState({ gaming: g });
      document.documentElement.dataset.animations = g || !useUi.getState().settings.animations ? "off" : "on";
    });
    return () => { u.then((f) => f()); };
  }, []);

  const spotifyOn = useSpotify((s) => s.active);
  const revealed = useUi((s) => s.revealed);
  const asked = useUi((s) => !!s.settings.appMode);
  // Nothing is drawn behind the loading screen: a see-through one really floats on the desktop.
  if (!revealed) return null;
  return (
    <div className="app-bg relative flex h-full flex-col overflow-clip">
      {!asked && <Welcome />}
      <ArtBackground />
      <OrbBackground />
      <DiscordBridge />
      <TitleBar />
      <div className="relative mt-3.5 flex min-h-0 flex-1 gap-3.5 px-3.5">
        <Sidebar />
        <main className="app-sheet app-main flex min-w-0 flex-1 flex-col overflow-hidden">
          <HubTabs />
          <div
            key={JSON.stringify(route)}
            className={`page-in min-h-0 flex-1 px-8 pt-5 ${fullHeight ? "flex flex-col pb-4" : "overflow-y-auto pb-10"}`}
          >
            <Suspense fallback={null}><Page route={route} /></Suspense>
          </div>
          <QueuePanel />
        </main>
      </div>
      {spotifyOn ? <Suspense fallback={null}><SpotifyBar /></Suspense> : <PlayerBar />}
      <Dialogs />
      <Toasts />
      <CommandPalette />
    </div>
  );
}

/** "Album art" background: the playing track's artwork, heavily blurred. */
function ArtBackground() {
  const on = useUi((s) => artBackgroundOn(s.settings));
  const accents = useUi((s) => coverAccentOn(s.settings));
  const art = usePlayer((s) => s.current?.artwork ?? null);
  // The accents follow the cover as well, so buttons never fight the glow behind them.
  useEffect(() => {
    let live = true;
    const use = (cover: [string, string] | null) => { if (live) { useUi.setState({ cover }); applyAppearance(useUi.getState().settings); } };
    if (!accents || !art || /^(https?:|data:)/.test(art)) use(null);
    else api.artworkPalette(art).then((p) => { const a = p && accentsFrom(p.primary, p.secondary); use(a ? [a[0].join(" "), a[1].join(" ")] : null); }).catch(() => use(null));
    return () => { live = false; };
  }, [accents, art]);
  // Heavily blurred anyway: a small thumbnail looks the same and costs a fraction of the memory.
  const src = thumbSrc(art, 96);
  if (!on || !src) return null;
  return <Glow src={src} className="app-art-bg" />;
}

/** "Orbs" background, in the accent colours in use (the cover's, a theme's or your own). */
function OrbBackground() {
  const settings = useUi((s) => s.settings), cover = useUi((s) => s.cover);
  const on = orbsOn(settings);
  const [look, setLook] = useState<{ a: string; b: string; bg: string } | null>(null);
  useEffect(() => {
    if (!on) { setLook(null); return; }
    const c = getComputedStyle(document.documentElement);
    const next = { a: c.getPropertyValue("--accent").trim(), b: c.getPropertyValue("--accent2").trim(), bg: c.getPropertyValue("--bg").trim() };
    setLook((l) => (l && l.a === next.a && l.b === next.b && l.bg === next.bg ? l : next));
  }, [on, settings, cover]);
  if (!on || !look) return null;
  return <Scene accent={look.a} accent2={look.b} bg={look.bg} blur={settings.glassBlur} zoom={settings.fontScale} />;
}

/** Keeps Discord Rich Presence in step with playback (only sends when something changes). */
function DiscordBridge() {
  const enabled = useUi((s) => s.settings.discordEnabled);
  useEffect(() => {
    if (!enabled) { api.discordPresence(null).catch(() => {}); return; }
    let lastKey = "";
    let lastPos = 0;
    let lastAt = 0;
    const send = () => {
      const p = usePlayer.getState();
      const t = p.current;
      const playing = p.status.state === "playing" && !!t;
      const speed = p.params.bypass ? 1 : p.params.speed;
      const packId = p.params.bypass ? null : usePackUi.getState().packId;
      const pack = packId ? [...useUi.getState().settings.customPacks, ...BUILTIN_PACKS].find((x) => x.id === packId)?.name : null;
      const detail = [pack, Math.abs(speed - 1) > 0.005 ? `${speed.toFixed(2)}x` : null].filter(Boolean).join(" · ") || null;
      const pos = p.status.position;
      const key = JSON.stringify([t?.id, playing, speed, detail]);
      // Re-send on changes, or when the position jumps (seek) beyond normal progress.
      const expected = lastPos + ((performance.now() - lastAt) / 1000) * speed;
      if (key === lastKey && Math.abs(pos - expected) < 3) return;
      lastKey = key;
      lastPos = pos;
      lastAt = performance.now();
      api.discordPresence(t ? {
        title: t.title, artist: t.artist ?? t.scUser ?? null, detail, playing,
        position: pos / speed, duration: p.status.duration ? p.status.duration / speed : null, url: p.info?.sourceUrl ?? t.scPermalink ?? null,
      } : null).catch(() => {});
    };
    const id = window.setInterval(send, 2000);
    send();
    return () => window.clearInterval(id);
  }, [enabled]);
  return null;
}

/** The loading screen, on top of the app until it is ready. Then it's gone for good. */
function Splash() {
  const [spec] = useState(savedLoader);
  const ready = useUi((s) => s.ready);
  const reopened = useUi((s) => s.reopened);
  const [stage, setStage] = useState<"on" | "leaving" | "gone">(spec.type === "none" ? "gone" : "on");
  const [since] = useState(() => performance.now());
  useEffect(() => {
    if (!ready) return;
    if (stage === "gone") { useUi.setState({ revealed: true }); return; }
    const still = document.documentElement.dataset.animations === "off";
    const wait = reopened || still ? 0 : Math.max(0, (spec.minMs ?? 1100) - (performance.now() - since));
    const a = window.setTimeout(() => { setStage("leaving"); useUi.setState({ revealed: true }); }, wait), b = window.setTimeout(() => setStage("gone"), wait + (still ? 0 : 500));
    return () => { window.clearTimeout(a); window.clearTimeout(b); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);
  // The window has no outline while it is see-through.
  useEffect(() => { if (stage === "gone" && isTauri) getCurrentWindow().setShadow(true).catch(() => {}); }, [stage]);
  // Something went badly wrong: show the window anyway instead of loading for ever.
  useEffect(() => { const id = window.setTimeout(() => useUi.setState({ ready: true }), 15000); return () => window.clearTimeout(id); }, []);
  return stage === "gone" ? null : <Loader spec={spec} leaving={stage === "leaving"} />;
}

export default function App() {
  return window.location.hash === "#mini" ? <MiniPlayer /> : <><MainApp /><Splash /></>;
}
