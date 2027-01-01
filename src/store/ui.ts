// Navigation, toasts, dialogs and app-wide settings.
import { create } from "zustand";
import { api } from "../lib/api";
import { applyTheme, BUILTIN_THEMES, DEFAULT_LOADER, rememberLoader, type HbhTheme, type LoaderSpec, type LoaderType } from "../lib/theme";

export type Route =
  | { name: "home" }
  | { name: "discover" }
  | { name: "library"; tab?: "tracks" | "artists" | "albums" | "genres"; artistId?: number; albumId?: number; genre?: string }
  | { name: "soundcloud" }
  | { name: "spotify" }
  | { name: "getmusic" }
  | { name: "playlists" }
  | { name: "playlist"; id: number }
  | { name: "favourites" }
  | { name: "recent" }
  | { name: "equalizer" }
  | { name: "viral" }
  | { name: "search"; q?: string }
  | { name: "tiktok" }
  | { name: "wrapped" }
  | { name: "profile" }
  | { name: "settings"; section?: string }
  | { name: "nowplaying" };

export interface Toast { id: number; text: string; kind: "info" | "success" | "error"; }

export interface Settings {
  accent: string;
  theme: "dark" | "midnight" | "slate" | "deep-ocean" | "plum";
  animations: boolean;
  compact: boolean;
  ambientArtwork: boolean;
  visualiserMode: "bars" | "wave" | "radial" | "spectrum";
  visualiserEnabled: boolean;
  closeToTray: boolean;
  /** Tray-only playback: unload the interface while the window is in the tray. */
  trayUnload: boolean;
  /** Look for a new release at start-up (installing always asks). */
  autoUpdate: boolean;
  startMinimized: boolean;
  gamingHideWindow: boolean;
  gamingMiniPlayer: boolean;
  miniOnTop: boolean;
  writeTagsToFiles: boolean;
  autoScan: boolean;
  defaultSpeed: number;
  /** Open the output device at each file's own sample rate when it supports it. */
  matchSourceRate: boolean;
  /** Now Playing panel: lyrics when the song has them ("auto"), or always one of the two. */
  npPanel: "auto" | "lyrics" | "visualiser";
  /** Normalise each track on its own, or keep an album's intended level differences. */
  normalizeMode: "track" | "album";
  /** Measure every track's loudness in the background (pauses in Gaming and Lite mode). */
  loudnessAnalysis: boolean;
  /** User-made Audio Packs. */
  customPacks: import("../lib/packs").AudioPack[];
  /** Favourite pack ids (built-in or custom). */
  favouritePacks: string[];
  /** Playlist id -> pack id: the pack applies while that playlist plays. */
  playlistPacks: Record<string, string>;
  /** Playlist id -> equalizer (preset name or saved bands) and speed used while it plays. */
  playlistTweaks: Record<string, { eq?: string | number[]; speed?: number }>;
  /** Recent universal searches, newest first. */
  searchHistory: string[];
  /** Watch library folders and add/remove music automatically. */
  watchFolders: boolean;
  /** Last TikTok data import and its matches. */
  tiktokImport: import("../pages/TikTok").TikTokSaved | null;
  /** Last weekly Wrapped the listener opened (period key, e.g. 2026-W50). */
  wrappedSeen: string;
  profile: import("../pages/Profile").Profile | null;
  discordEnabled: boolean;
  discordAppId: string;
  // Appearance
  customAccent: string | null;
  customAccent2: string | null;
  glassBlur: number;
  panelOpacity: number;
  background: "aurora" | "mesh" | "solid" | "artwork";
  corners: "round" | "soft" | "sharp";
  fontScale: number;
  // Performance
  liteMode: boolean;
  visualiserFps: number;
  /** How the listener chose to listen on first start ("" = not asked yet). */
  appMode: "" | "files" | "spotify";
  /** Imported themes, newest first. */
  customThemes: HbhTheme[];
  /** Active theme: a built-in name, "my:<name>", or null. */
  themeName: string | null;
  /** Loading animation: "theme" or a loader type. */
  loader: string;
  /** Where downloads and conversions go ("" = Music\\HumbleBountyHunter). */
  musicFolder: string;
  downloadFormat: "original" | "flac" | "mp3" | "wav";
}

const DEFAULTS: Settings = {
  accent: "violet",
  theme: "dark",
  animations: true,
  compact: false,
  ambientArtwork: true,
  visualiserMode: "bars",
  visualiserEnabled: true,
  closeToTray: true,
  trayUnload: true,
  autoUpdate: true,
  startMinimized: false,
  gamingHideWindow: true,
  gamingMiniPlayer: false,
  miniOnTop: true,
  writeTagsToFiles: false,
  autoScan: true,
  defaultSpeed: 1,
  matchSourceRate: false,
  normalizeMode: "track",
  npPanel: "auto",
  loudnessAnalysis: true,
  customPacks: [],
  favouritePacks: [],
  playlistPacks: {},
  playlistTweaks: {},
  searchHistory: [],
  watchFolders: true,
  tiktokImport: null,
  wrappedSeen: "",
  profile: null,
  discordEnabled: false,
  discordAppId: "",
  customAccent: null,
  customAccent2: null,
  glassBlur: 24,
  panelOpacity: 1,
  background: "aurora",
  corners: "round",
  fontScale: 1,
  liteMode: false,
  visualiserFps: 60,
  appMode: "",
  customThemes: [],
  themeName: null,
  loader: "theme",
  musicFolder: "",
  downloadFormat: "original",
};

/** Choosing one of these by hand turns a theme off, so the choice is always visible. */
const THEMED: (keyof Settings)[] = ["theme", "accent", "customAccent", "customAccent2", "background", "glassBlur", "panelOpacity", "corners"];

interface UiState {
  route: Route;
  history: Route[];
  toasts: Toast[];
  settings: Settings;
  gaming: boolean;
  /** The library and last session are loaded: the loading screen can go. */
  ready: boolean;
  /** The loading screen has finished, so the app may be drawn. */
  revealed: boolean;
  /** The window was opened again from the tray (no need to linger on the loading screen). */
  reopened: boolean;
  queueOpen: boolean;
  search: string;
  libraryVersion: number;
  dialog: null | { kind: "addToPlaylist"; trackIds: number[] } | { kind: "editTrack"; trackId: number } | { kind: "newPlaylist"; trackIds?: number[] } | { kind: "smartPlaylist"; id?: number; name?: string; rules?: import("../components/SmartPlaylist").Rules };
  go(r: Route): void;
  back(): void;
  setSetting<K extends keyof Settings>(k: K, v: Settings[K]): void;
  loadSettings(): Promise<void>;
  setGaming(on: boolean): void;
  bumpLibrary(): void;
}

let toastId = 1;

export const useUi = create<UiState>((set, get) => ({
  route: { name: "home" },
  history: [],
  toasts: [],
  settings: DEFAULTS,
  gaming: false,
  ready: false,
  revealed: false,
  reopened: false,
  queueOpen: false,
  search: "",
  libraryVersion: 0,
  dialog: null,
  go(r) {
    const cur = get().route;
    if (JSON.stringify(cur) === JSON.stringify(r)) return;
    set((s) => ({ route: r, history: [...s.history.slice(-30), cur] }));
  },
  back() {
    const h = get().history;
    if (!h.length) return;
    set({ route: h[h.length - 1], history: h.slice(0, -1) });
  },
  setSetting(k, v) {
    if (THEMED.includes(k) && get().settings.themeName) get().setSetting("themeName", null);
    set((s) => ({ settings: { ...s.settings, [k]: v } }));
    applyAppearance(get().settings);
    api.setSetting(k, v).catch(() => {});
  },
  async loadSettings() {
    try {
      const all = await api.settings();
      const merged = { ...DEFAULTS } as Settings;
      for (const k of Object.keys(DEFAULTS) as (keyof Settings)[]) {
        if (all[k] !== undefined && all[k] !== null) (merged as unknown as Record<string, unknown>)[k] = all[k];
      }
      set({ settings: merged, gaming: !!all["gamingMode"] });
      applyAppearance(merged);
    } catch {
      applyAppearance(DEFAULTS);
    }
  },
  setGaming(on) {
    set({ gaming: on });
    api.gamingSet(on).catch(() => {});
  },
  bumpLibrary() {
    set((s) => ({ libraryVersion: s.libraryVersion + 1 }));
  },
}));

export function activeTheme(s: Settings): HbhTheme | null {
  if (!s.themeName) return null;
  return (s.themeName.startsWith("my:") ? s.customThemes.find((t) => `my:${t.name}` === s.themeName) : BUILTIN_THEMES.find((t) => t.name === s.themeName)) ?? null;
}
export function activeLoader(s: Settings): LoaderSpec {
  const own = activeTheme(s)?.loader;
  if (s.loader === "theme") return own ?? DEFAULT_LOADER;
  return own?.type === s.loader ? own : { ...DEFAULT_LOADER, type: s.loader as LoaderType, transparent: s.loader !== "code-rain" };
}

export function applyAppearance(s: Settings) {
  const r = document.documentElement;
  r.dataset.accent = s.accent;
  r.dataset.theme = s.theme;
  r.dataset.animations = s.animations && !s.liteMode && !useUi.getState().gaming ? "on" : "off";
  r.dataset.compact = s.compact ? "on" : "off";
  r.dataset.background = s.liteMode ? "solid" : s.background;
  r.dataset.lite = s.liteMode ? "on" : "off";
  const hex = (h: string | null) => {
    const m = h?.match(/^#([0-9a-f]{6})$/i);
    if (!m) return null;
    const n = parseInt(m[1], 16);
    return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
  };
  const a = hex(s.customAccent), b = hex(s.customAccent2);
  if (a) r.style.setProperty("--accent", a); else r.style.removeProperty("--accent");
  if (b) r.style.setProperty("--accent2", b); else r.style.removeProperty("--accent2");
  r.style.setProperty("--glass-blur", `${s.liteMode ? 0 : s.glassBlur}px`);
  r.style.setProperty("--panel-alpha", String(s.panelOpacity));
  r.dataset.corners = s.corners;
  applyTheme(activeTheme(s), s.liteMode);
  rememberLoader(activeLoader(s));
  // Whole-interface scale (text, spacing and controls together).
  (document.body.style as CSSStyleDeclaration & { zoom: string }).zoom = String(s.fontScale);
}

export function toast(text: string, kind: Toast["kind"] = "info", ms = 3200) {
  const id = toastId++;
  useUi.setState((s) => ({ toasts: [...s.toasts.slice(-3), { id, text, kind }] }));
  setTimeout(() => useUi.setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), ms);
}

window.addEventListener("sonora:library-changed", () => useUi.getState().bumpLibrary());
