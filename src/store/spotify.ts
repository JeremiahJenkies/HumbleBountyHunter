// Spotify mode. Sign-in and requests go through Rust; the sound is played by Spotify itself, either
// by its official web player inside this window or on another Spotify device. It is kept apart from
// the app's own player: one pauses when the other starts, and no effects ever touch it.
import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { usePlayer } from "./player";
import { toast } from "./ui";

export interface SpStatus { clientId: string | null; redirectUri: string; signedIn: boolean }
export interface SpTrack { uri: string; id: string; name: string; artists: string; album: string; image: string | null; durationMs: number; url: string }
export interface SpList { id: string; uri: string; kind: "playlist" | "album"; name: string; by: string; image: string | null; count: number | null; url: string }
export interface SpDevice { id: string; name: string; type: string; is_active: boolean }
export interface SpPlayback { track: SpTrack | null; playing: boolean; positionMs: number; at: number; shuffle: boolean; repeat: "off" | "context" | "track" }

/* eslint-disable @typescript-eslint/no-explicit-any */
type Raw = any;
export const spotify = <T = Raw>(method: string, path: string, body?: unknown) => invoke<T>("spotify_request", { method, path, body: body ?? null });

const image = (l: Raw): string | null => (Array.isArray(l) && l.length ? (l.find((i: Raw) => i.width && i.width <= 320) ?? l[l.length - 1]).url : null);
export function mapTrack(t: Raw): SpTrack | null {
  if (!t?.uri || t.type === "episode") return null;
  // The web player calls the id of a relinked track something else; the uri is always there.
  const id = t.id ?? t.uri.split(":")[2];
  return { uri: t.uri, id, name: t.name, artists: (t.artists ?? []).map((a: Raw) => a.name).join(", "), album: t.album?.name ?? "", image: image(t.album?.images), durationMs: t.duration_ms ?? 0, url: t.external_urls?.spotify ?? `https://open.spotify.com/track/${id}` };
}
export function mapList(l: Raw, kind: SpList["kind"]): SpList | null {
  if (!l?.uri) return null;
  // Playlists hold "items" since February 2026 ("tracks" before).
  const count = kind === "album" ? l.total_tracks : (l.items ?? l.tracks)?.total;
  return { id: l.id, uri: l.uri, kind, name: l.name, by: kind === "album" ? (l.artists ?? []).map((a: Raw) => a.name).join(", ") : l.owner?.display_name ?? "", image: image(l.images), count: count ?? null, url: l.external_urls?.spotify ?? `https://open.spotify.com/${kind}/${l.id}` };
}
/** Songs out of any list reply: saved tracks, playlist items, album tracks or search results. */
export const mapTracks = (items: Raw[]): SpTrack[] => (items ?? []).map((i) => mapTrack(i?.item ?? i?.track ?? i)).filter((t): t is SpTrack => !!t);

interface SpState {
  status: SpStatus | null;
  /** Spotify is what's playing (its bar replaces the normal one). */
  active: boolean;
  /** This window's own Spotify device, once its player has loaded. */
  here: string | null;
  device: string | null;
  deviceName: string;
  playback: SpPlayback;
  volume: number;
  load(): Promise<void>;
  setClientId(id: string): Promise<void>;
  connect(): Promise<void>;
  disconnect(): Promise<void>;
  play(what: { context: string; at?: string } | { uris: string[]; at?: string }): Promise<void>;
  toggle(): void;
  next(): void;
  previous(): void;
  seek(ms: number): void;
  setVolume(v: number): void;
  setShuffle(on: boolean): void;
  cycleRepeat(): void;
  useDevice(d: SpDevice): Promise<void>;
  stop(): void;
}

let player: Raw = null;
let starting: Promise<string> | null = null;
let poll = 0;
const nothing: SpPlayback = { track: null, playing: false, positionMs: 0, at: 0, shuffle: false, repeat: "off" };
const complain = (e: unknown) => toast(String((e as Error)?.message ?? e), "error", 7000);

/** Load Spotify's player into this window (only when something is first played here). */
function startPlayer(): Promise<string> {
  const have = useSpotify.getState().here;
  if (have) return Promise.resolve(have);
  starting ??= new Promise<string>((resolve, reject) => {
    const give = (m: string) => { starting = null; player?.disconnect(); player = null; reject(new Error(m)); };
    const timer = window.setTimeout(() => give("Spotify's player didn't start. Check your connection, or choose another device."), 20000);
    (window as Raw).onSpotifyWebPlaybackSDKReady = () => {
      player = new (window as Raw).Spotify.Player({
        name: "HumbleBountyHunter",
        volume: useSpotify.getState().volume,
        enableMediaSession: true,
        getOAuthToken: (cb: (t: string) => void) => { invoke<string>("spotify_token").then(cb).catch(complain); },
      });
      player.addListener("ready", ({ device_id }: { device_id: string }) => { window.clearTimeout(timer); useSpotify.setState({ here: device_id }); resolve(device_id); });
      player.addListener("not_ready", () => { useSpotify.setState({ here: null }); starting = null; });
      player.addListener("initialization_error", () => { window.clearTimeout(timer); give("This PC can't play protected audio here. Choose another Spotify device instead."); });
      player.addListener("authentication_error", () => { window.clearTimeout(timer); give("Your Spotify sign-in has expired. Connect again."); });
      player.addListener("account_error", () => { window.clearTimeout(timer); give("Spotify only lets apps play music for Premium accounts."); });
      player.addListener("playback_error", ({ message }: { message: string }) => complain(`Spotify: ${message}`));
      player.addListener("player_state_changed", (s: Raw) => {
        const st = useSpotify.getState();
        if (st.device !== st.here) return;
        if (!s) { useSpotify.setState({ playback: { ...st.playback, playing: false } }); return; }
        useSpotify.setState({ playback: { track: mapTrack(s.track_window.current_track), playing: !s.paused, positionMs: s.position, at: performance.now(), shuffle: s.shuffle, repeat: (["off", "context", "track"] as const)[s.repeat_mode] ?? "off" } });
      });
      player.connect().then((ok: boolean) => { if (!ok) { window.clearTimeout(timer); give("Spotify's player couldn't connect."); } });
    };
    if ((window as Raw).Spotify) { (window as Raw).onSpotifyWebPlaybackSDKReady(); return; }
    const s = document.createElement("script");
    s.src = "https://sdk.scdn.co/spotify-player.js";
    s.onerror = () => { s.remove(); window.clearTimeout(timer); give("Spotify can't be reached."); };
    document.head.append(s);
  });
  return starting;
}

/** Other devices don't report back, so ask every 5 seconds while one of them is playing. */
async function refresh() {
  const s = useSpotify.getState();
  if (!s.active || s.device === s.here || document.hidden) return;
  try {
    const p = await spotify("GET", "/me/player");
    if (useSpotify.getState().device === useSpotify.getState().here) return;
    useSpotify.setState({
      playback: p ? { track: mapTrack(p.item), playing: !!p.is_playing, positionMs: p.progress_ms ?? 0, at: performance.now(), shuffle: !!p.shuffle_state, repeat: p.repeat_state ?? "off" } : { ...s.playback, playing: false },
      ...(p?.device ? { deviceName: p.device.name } : {}),
    });
  } catch { /* next time */ }
}
const soon = () => window.setTimeout(refresh, 700);

export const useSpotify = create<SpState>((set, get) => {
  const onHere = () => player && get().device === get().here;
  const q = (extra = "") => `device_id=${encodeURIComponent(get().device ?? "")}${extra}`;
  const send = (method: string, path: string, body?: unknown) => spotify(method, path, body).then(soon).catch(complain);
  const clear = () => {
    window.clearInterval(poll);
    poll = 0;
    player?.disconnect();
    player = null;
    starting = null;
    set({ active: false, here: null, device: null, deviceName: "", playback: nothing });
  };
  return {
    status: null, active: false, here: null, device: null, deviceName: "", playback: nothing, volume: 0.8,
    async load() { set({ status: await invoke<SpStatus>("spotify_status") }); },
    async setClientId(id) { set({ status: await invoke<SpStatus>("spotify_set_client_id", { clientId: id }) }); },
    async connect() { await invoke("spotify_connect"); await get().load(); },
    async disconnect() { clear(); await invoke("spotify_disconnect"); await get().load(); },
    async play(what) {
      try {
        const local = usePlayer.getState();
        if (local.status.state === "playing") local.toggle();
        if (!get().device) { const id = await startPlayer(); set({ device: id, deviceName: "This app" }); }
        const offset = what.at ? { offset: { uri: what.at } } : {};
        await spotify("PUT", `/me/player/play?${q()}`, "context" in what ? { context_uri: what.context, ...offset } : { uris: what.uris, ...offset });
        set({ active: true });
        if (!poll) poll = window.setInterval(refresh, 5000);
        soon();
      } catch (e) { complain(e); }
    },
    toggle() {
      const p = get().playback;
      if (onHere()) { player.togglePlay(); return; }
      set({ playback: { ...p, playing: !p.playing, positionMs: spotifyPosition(), at: performance.now() } });
      send("PUT", `/me/player/${p.playing ? "pause" : "play"}?${q()}`);
    },
    next() { if (onHere()) player.nextTrack(); else send("POST", `/me/player/next?${q()}`); },
    previous() { if (onHere()) player.previousTrack(); else send("POST", `/me/player/previous?${q()}`); },
    seek(ms) {
      set((s) => ({ playback: { ...s.playback, positionMs: ms, at: performance.now() } }));
      if (onHere()) player.seek(ms); else send("PUT", `/me/player/seek?${q(`&position_ms=${Math.round(ms)}`)}`);
    },
    setVolume(v) { set({ volume: v }); if (onHere()) player.setVolume(v); else send("PUT", `/me/player/volume?${q(`&volume_percent=${Math.round(v * 100)}`)}`); },
    setShuffle(on) { set((s) => ({ playback: { ...s.playback, shuffle: on } })); send("PUT", `/me/player/shuffle?${q(`&state=${on}`)}`); },
    cycleRepeat() {
      const r = ({ off: "context", context: "track", track: "off" } as const)[get().playback.repeat];
      set((s) => ({ playback: { ...s.playback, repeat: r } }));
      send("PUT", `/me/player/repeat?${q(`&state=${r}`)}`);
    },
    async useDevice(d) {
      try {
        const id = d.id === "here" ? await startPlayer() : d.id;
        const was = get();
        if (was.active) await spotify("PUT", "/me/player", { device_ids: [id], play: was.playback.playing });
        set({ device: id, deviceName: d.id === "here" ? "This app" : d.name });
        soon();
      } catch (e) { complain(e); }
    },
    stop() {
      if (!get().active) return;
      if (get().playback.playing) get().toggle();
      window.clearInterval(poll);
      poll = 0;
      set({ active: false });
    },
  };
});

export function spotifyPosition(): number {
  const { playback: p } = useSpotify.getState();
  return Math.min(p.track?.durationMs ?? 0, p.positionMs + (p.playing ? performance.now() - p.at : 0));
}

// Starting a song of your own pauses Spotify.
usePlayer.subscribe((s, was) => {
  if (s.status.state === "playing" && was.status.state !== "playing" && useSpotify.getState().active) useSpotify.getState().stop();
});
// While this window is the speaker, closing to the tray must not close it.
useSpotify.subscribe((s, was) => {
  const on = s.active && s.device === s.here && s.playback.playing, before = was.active && was.device === was.here && was.playback.playing;
  if (on !== before) invoke("ui_playing", { on }).catch(() => {});
});
