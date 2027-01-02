// The six places in the sidebar and the pages inside each of them.
import type { Route, Settings } from "../store/ui";

export interface HubTab { route: Route; label: string }
export interface Hub { id: "home" | "search" | "library" | "spotify" | "sound" | "settings"; label: string; tabs: HubTab[] }

/** Pages only appear once they have something to show (a connected source, an import). */
export function hubs(s: Pick<Settings, "appMode" | "tiktokImport">, soundcloud: boolean): Hub[] {
  const all: Hub[] = [
    { id: "home", label: "Home", tabs: [{ route: { name: "home" }, label: "For you" }, { route: { name: "recent" }, label: "History" }, { route: { name: "wrapped" }, label: "Wrapped" }] },
    { id: "search", label: "Search", tabs: [
      { route: { name: "search" }, label: "Search" }, { route: { name: "discover" }, label: "Discover" }, { route: { name: "getmusic" }, label: "Get Music" }, { route: { name: "community" }, label: "Community" },
      ...(soundcloud ? [{ route: { name: "soundcloud" } as Route, label: "SoundCloud" }] : []),
    ] },
    { id: "library", label: "Library", tabs: [
      { route: { name: "library" }, label: "Songs" }, { route: { name: "playlists" }, label: "Playlists" }, { route: { name: "favourites" }, label: "Favourites" },
      ...(s.tiktokImport ? [{ route: { name: "tiktok" } as Route, label: "TikTok" }] : []),
      { route: { name: "tidy" }, label: "Tidy up" },
    ] },
    { id: "spotify", label: "Spotify", tabs: [{ route: { name: "spotify" }, label: "Spotify" }] },
    { id: "sound", label: "Sound", tabs: [{ route: { name: "viral" }, label: "Viral Audio" }, { route: { name: "equalizer" }, label: "Equalizer" }, { route: { name: "mix" }, label: "Mixer" }] },
    { id: "settings", label: "Settings", tabs: [{ route: { name: "settings" }, label: "Settings" }] },
  ];
  return all.filter((h) => h.id !== "spotify" || s.appMode === "spotify");
}

/** Pages that belong to a hub without having a tab of their own. */
const INSIDE: Partial<Record<Route["name"], Hub["id"]>> = { playlist: "library", tiktok: "library", soundcloud: "search" };

export function hubOf(r: Route, list: Hub[]): Hub | null {
  return list.find((h) => h.tabs.some((t) => t.route.name === r.name)) ?? list.find((h) => h.id === INSIDE[r.name]) ?? null;
}
/** Is `tab` the one to highlight on page `r`? */
export function onTab(tab: HubTab, r: Route): boolean {
  return tab.route.name === r.name || (tab.route.name === "playlists" && r.name === "playlist");
}
