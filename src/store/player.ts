// Playback state: queue, shuffle/repeat, gapless hand-over, history recording and engine sync.
import { create } from "zustand";
import { FX_DEFAULTS, onPlayContext, usePackUi, type PlayContext } from "../lib/packs";
import { api, type SavedSession, emit, on, type AudioParams, type EngineEvent, type UnifiedTrack, type LoadInfo, type ScTrack, type Status, type Track } from "../lib/api";
import { clampSpeed, shuffleOrder, stepSpeed } from "../lib/format";
import { initSongSound, quietly, soundChosen, useSoundOf, type SongSound } from "../lib/songSound";
import { toast, useUi } from "./ui";

export type Repeat = "off" | "all" | "one";

export const DEFAULT_PEQ: AudioParams["peq"] = [80, 160, 400, 1000, 2500, 5000, 8000, 12000].map((freq, i) => ({
  enabled: true, kind: i === 0 ? "lowShelf" : i === 7 ? "highShelf" : "peak", freq, gainDb: 0, q: i === 0 || i === 7 ? 0.71 : 1,
}));

const DEFAULT_PARAMS: AudioParams = {
  speed: 1, semitones: 0, preservePitch: true, volume: 0.8, muted: false, gainDb: 0, balance: 0, normalize: false,
  eqEnabled: true, eq: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], bassDb: 0, trebleDb: 0, reverbMix: 0, reverbSize: 0.5,
  autopanRate: 0, autopanDepth: 1, lowpassHz: 20000, highpassHz: 20, bypass: false, autoHeadroom: true,
  eqParametric: false, peq: DEFAULT_PEQ,
  ...FX_DEFAULTS,
};

interface PlayerState {
  ready: boolean;
  queue: number[];
  order: number[]; // indices into queue, in play order
  pos: number; // index into order
  shuffle: boolean;
  repeat: Repeat;
  tracks: Record<number, Track>;
  current: Track | null;
  info: LoadInfo | null;
  status: Status;
  statusAt: number;
  params: AudioParams;
  loading: boolean;
  listened: number;
  lastPos: number;
  /** A–B loop points in song seconds. It repeats once both are set. */
  loop: { a: number | null; b: number | null };

  init(): Promise<void>;
  /** `ctx` tells linked sounds where playback came from (e.g. a playlist with an Audio Pack). */
  playTracks(ids: number[], start?: number, startSecs?: number, ctx?: PlayContext): Promise<void>;
  /** Play tracks from any provider in one queue (unplayable ones are skipped). */
  playUnified(tracks: UnifiedTrack[], start?: number): Promise<void>;
  playSc(tracks: ScTrack[], start?: number): Promise<void>;
  enqueue(ids: number[], playNext?: boolean): Promise<void>;
  jumpTo(orderIndex: number): Promise<void>;
  removeAt(orderIndex: number): void;
  moveInQueue(from: number, to: number): void;
  clearQueue(): void;
  next(auto?: boolean): Promise<void>;
  previous(): Promise<void>;
  toggle(): Promise<void>;
  seek(secs: number): void;
  seekBy(delta: number): void;
  setLoop(a: number | null, b: number | null): void;
  setParams(p: Partial<AudioParams>): void;
  speedStep(up: boolean): void;
  toggleShuffle(): void;
  cycleRepeat(): void;
  toggleFavourite(id: number): Promise<void>;
  refreshTrack(id: number): Promise<void>;
  upcoming(): Track[];
}

const blankStatus: Status = { state: "stopped", position: 0, duration: null, track: 0, buffering: false, speed: 1, outRate: 48000 };

/** Recent device/engine events for the diagnostics panel (newest first, last 30). */
export const audioEventLog: { at: number; text: string }[] = [];
function logAudioEvent(text: string) {
  audioEventLog.unshift({ at: Date.now(), text });
  audioEventLog.length = Math.min(audioEventLog.length, 30);
}

/** Songs kept in memory. Long queues load their details a stretch at a time. */
const KEEP_TRACKS = 600;
function pruneTracks() {
  const s = usePlayer.getState();
  const ids = Object.keys(s.tracks);
  if (ids.length <= KEEP_TRACKS * 1.5) return;
  const keep = new Set<number>();
  for (let i = Math.max(0, s.pos - 50); i < Math.min(s.order.length, s.pos + KEEP_TRACKS); i++) keep.add(s.queue[s.order[i]]);
  if (s.current) keep.add(s.current.id);
  usePlayer.setState({ tracks: Object.fromEntries([...keep].filter((id) => s.tracks[id]).map((id) => [id, s.tracks[id]])) });
}

/** Interpolated playhead so progress bars move smoothly between the engine's 4 Hz updates. */
export function livePosition(s = usePlayer.getState()): number {
  const st = s.status;
  if (st.state !== "playing" || st.buffering) return st.position;
  const dt = (performance.now() - s.statusAt) / 1000;
  const p = st.position + Math.min(dt, 0.5) * s.params.speed;
  return st.duration ? Math.min(p, st.duration) : p;
}

/** The speed you actually hear (Original Audio and locked songs play at 1x). */
export function heardSpeed(s: Pick<PlayerState, "params" | "info">): number {
  return s.params.bypass || s.info?.locked ? 1 : Math.max(0.5, s.params.speed);
}

function dropLoop() {
  const s = usePlayer.getState();
  if (s.loop.a == null && s.loop.b == null) return;
  if (s.current && s.loop.a != null && s.loop.b != null) api.setLoop(s.current.id, null).catch(() => {});
  usePlayer.setState({ loop: { a: null, b: null } });
}

let paramTimer: number | undefined;
let pendingParams: Partial<AudioParams> = {};
let sessionTimer: number | undefined;

function currentId(s: PlayerState): number | null {
  if (!s.order.length) return null;
  return s.queue[s.order[s.pos]] ?? null;
}

function nextOrderIndex(s: PlayerState): number | null {
  if (!s.order.length) return null;
  if (s.repeat === "one") return s.pos;
  if (s.pos + 1 < s.order.length) return s.pos + 1;
  return s.repeat === "all" ? 0 : null;
}

export async function ensureTracks(ids: number[]) {
  const st = usePlayer.getState();
  const missing = [...new Set(ids.filter((id) => !st.tracks[id]))];
  if (!missing.length) return;
  const rows: Track[] = [];
  for (let i = 0; i < missing.length; i += 500) rows.push(...(await api.tracksByIds(missing.slice(i, i + 500))));
  usePlayer.setState((s) => ({ tracks: { ...s.tracks, ...Object.fromEntries(rows.map((t) => [t.id, t])) } }));
}

function flushListen() {
  const s = usePlayer.getState();
  const t = s.current;
  if (!t) return;
  const need = Math.min(30, Math.max(5, t.duration * 0.5));
  if (s.listened >= need) {
    api.recordPlay(t.id, s.listened, s.params.speed, s.params.bypass ? null : usePackUi.getState().packId).catch(() => {});
  }
  usePlayer.setState({ listened: 0 });
}

async function syncNext() {
  const s = usePlayer.getState();
  const ni = nextOrderIndex(s);
  const { useSleep } = await import("./sleep");
  const stop = useSleep.getState().afterTrack;
  const id = ni == null || s.repeat === "one" || stop ? null : s.queue[s.order[ni]];
  // Keep details ready for the songs coming up (long queues aren't loaded whole).
  await ensureTracks(s.order.slice(s.pos, s.pos + 60).map((o) => s.queue[o]).concat(id != null ? [id] : []));
  const t = id != null ? usePlayer.getState().tracks[id] : undefined;
  pruneTracks();
  await api.setNext(t && t.source === "local" ? t.id : null).catch(() => false);
}

function announce(t: Track | null) {
  const text = t ? `${t.title} — ${t.artist ?? t.scUser ?? "Unknown artist"}` : "HumbleBountyHunter";
  api.trayNowPlaying(text).catch(() => {});
  emit("now-playing", { track: t, params: usePlayer.getState().params, info: usePlayer.getState().info }).catch(() => {});
}

function sessionNow() {
  const s = usePlayer.getState();
  return { queue: s.queue.slice(0, 5000), order: s.order.slice(0, 5000), pos: s.pos, shuffle: s.shuffle, repeat: s.repeat, position: livePosition(s) };
}

/** Save the session now (before an update restarts the app). */
export function flushSession(): Promise<void> {
  window.clearTimeout(sessionTimer);
  return api.setSetting("session", sessionNow()).catch(() => {});
}

function saveSession() {
  window.clearTimeout(sessionTimer);
  sessionTimer = window.setTimeout(() => {
    api.setSetting("session", sessionNow()).catch(() => {});
  }, 1500);
}

async function loadAt(orderIndex: number, autoplay = true, startSecs = 0) {
  flushListen();
  dropLoop();
  const s = usePlayer.getState();
  const id = s.queue[s.order[orderIndex]];
  if (id == null) return;
  await ensureTracks([id]);
  const t = usePlayer.getState().tracks[id];
  usePlayer.setState({ pos: orderIndex, current: t ?? null, loading: true, lastPos: startSecs });
  await useSoundOf(id);
  try {
    const info = await api.load(id, startSecs, autoplay);
    usePlayer.setState({ info, loading: false });
    if (info.locked && info.lockReason) toast(info.lockReason, "info", 6000);
    if (info.preview) toast("SoundCloud only allows a 30-second preview of this track.", "info", 5000);
  } catch (e) {
    usePlayer.setState({ loading: false, info: null });
    toast(`Couldn't play “${t?.title ?? "track"}”: ${e}`, "error", 6000);
    // Skip broken entries automatically, but never loop forever.
    const st = usePlayer.getState();
    if (autoplay && st.order.length > 1 && orderIndex + 1 < st.order.length) {
      setTimeout(() => loadAt(orderIndex + 1, true), 400);
    }
    return;
  }
  announce(usePlayer.getState().current);
  syncNext();
  saveSession();
}

export const usePlayer = create<PlayerState>((set, get) => ({
  ready: false,
  queue: [],
  order: [],
  pos: 0,
  shuffle: false,
  repeat: "off",
  tracks: {},
  current: null,
  info: null,
  status: blankStatus,
  statusAt: 0,
  params: DEFAULT_PARAMS,
  loading: false,
  listened: 0,
  lastPos: 0,
  loop: { a: null, b: null },

  async init() {
    if (get().ready) return;
    set({ ready: true });
    try {
      set({ params: await api.getParams() });
    } catch {
      /* backend not ready */
    }
    on<Status>("player-status", (st) => {
      const s = get();
      // Count real listening time for history (ignores seeks).
      let listened = s.listened;
      if (st.state === "playing" && s.current && st.track === s.current.id) {
        const d = st.position - s.lastPos;
        if (d > 0 && d < 2.5) listened += d / Math.max(0.5, s.params.speed);
      }
      set({ status: st, statusAt: performance.now(), listened, lastPos: st.position });
    });
    on<AudioParams>("params-changed", (p) => set({ params: p }));
    on<EngineEvent>("engine-event", async (e) => {
      const s = get();
      if (e.type === "ended") {
        const { consumeStopAfterTrack } = await import("./sleep");
        if (s.current && e.track === s.current.id && !consumeStopAfterTrack()) await get().next(true);
      } else if (e.type === "trackChanged") {
        // Gapless hand-over already happened inside the engine; follow it.
        flushListen();
        usePlayer.setState({ loop: { a: null, b: null } });
        const ni = nextOrderIndex(s);
        if (ni != null && s.queue[s.order[ni]] === e.track) {
          set({ pos: ni, current: s.tracks[e.track] ?? null, info: { trackId: e.track, locked: false, lockReason: null, preview: false, licence: null }, lastPos: 0 });
          void useSoundOf(e.track);
          announce(get().current);
          syncNext();
          saveSession();
        }
      } else if (e.type === "error") {
        logAudioEvent(`Error: ${e.message}`);
        toast(e.message, "error", 6000);
      } else if (e.type === "deviceChanged") {
        logAudioEvent(`Output: ${e.name} at ${(e.rate / 1000).toFixed(1)} kHz`);
        toast(`Audio output: ${e.name} · ${(e.rate / 1000).toFixed(1)} kHz`, "info", 3000);
      }
    });
    // Media keys, headset buttons and the Windows media overlay.
    on<{ action: string; secs: number | null }>("media-control", ({ action, secs }) => {
      const p = get();
      const playing = p.status.state === "playing";
      if (action === "toggle" || (action === "play" && !playing) || (action === "pause" && playing)) p.toggle();
      else if (action === "next") p.next();
      else if (action === "previous") p.previous();
      else if (action === "seekTo" && secs != null) p.seek(secs);
      else if (action === "seekBy" && secs != null) p.seekBy(secs);
      else if (action === "raise") api.showMain().catch(() => {});
    });
    on<string>("shortcut-action", (a) => {
      const p = get();
      if (a === "playPause") p.toggle();
      else if (a === "next") p.next();
      else if (a === "previous") p.previous();
      else if (a === "speedUp" || a === "slowDown" || a === "resetSpeed") soundChosen();
    });
    on<string>("mini-action", (a) => {
      const p = get();
      if (a === "next") p.next();
      else if (a === "previous") p.previous();
      else if (a === "toggle") p.toggle();
      else if (a === "hello") announce(p.current);
    });
    // Tray-only playback: save the queue at once when the interface is about to be unloaded.
    on("ui-unloading", () => {
      window.clearTimeout(sessionTimer);
      flushListen();
      api.setSetting("session", sessionNow()).catch(() => {}).finally(() => api.uiUnloadReady().catch(() => {}));
    });
    // Restore the last session, paused at the same spot. If the music kept playing from the tray
    // while the interface was unloaded, take that queue back and carry on without a break.
    try {
      const handed = await api.uiAttach().catch(() => null);
      if (handed) useUi.setState({ reopened: true });
      const all = await api.settings();
      const { settings } = useUi.getState();
      initSongSound({
        params: () => get().params, set: (p) => get().setParams(p), trackId: () => get().current?.id ?? null,
        enabled: () => useUi.getState().settings.rememberSongSound,
      }, (all["baseSound"] as SongSound | undefined) ?? null, handed ? null : settings.defaultSpeed);
      const sess = handed ?? (all["session"] as SavedSession | undefined);
      if (sess && sess.queue?.length) {
        set({ queue: sess.queue, order: sess.order?.length === sess.queue.length ? sess.order : sess.queue.map((_, i) => i), pos: Math.min(sess.pos ?? 0, sess.queue.length - 1), shuffle: !!sess.shuffle, repeat: sess.repeat ?? "off" });
        const restored = get();
        await ensureTracks(restored.order.slice(Math.max(0, restored.pos - 20), restored.pos + 200).map((o) => restored.queue[o]));
        const st = get();
        const id = currentId(st);
        if (id != null && st.tracks[id]) {
          set({ current: st.tracks[id] });
          const live = handed ? await api.status().catch(() => null) : null;
          if (live && live.track === id && live.state !== "stopped") {
            set({ status: live, statusAt: performance.now(), lastPos: live.position });
            announce(get().current);
            syncNext();
          } else if (st.tracks[id].source === "local") {
            await loadAt(st.pos, false, sess.position ?? 0);
          }
        }
      }
    } catch {
      /* fresh install */
    }
    window.setInterval(() => {
      if (get().status.state === "playing") saveSession();
    }, 10_000);
  },

  async playTracks(ids, start = 0, startSecs = 0, ctx) {
    if (!ids.length) return;
    flushListen(); // credit the previous song with the sound it was played with
    quietly(() => onPlayContext(ctx ?? null));
    const shuffle = get().shuffle;
    const order = shuffle ? shuffleOrder(ids.length, start) : ids.map((_, i) => i);
    set({ queue: ids, order, pos: shuffle ? 0 : start });
    ensureTracks(order.slice(0, 200).map((i) => ids[i]));
    await loadAt(shuffle ? 0 : start, true, startSecs);
  },

  async playUnified(tracks, start = 0) {
    const target = tracks[start];
    const playable = tracks.filter((t) => t.availability === "playable" || t.availability === "preview");
    if (!playable.length) {
      toast("None of these tracks can be played here.", "error");
      return;
    }
    try {
      // Resolve every track to a library id, keeping queue order.
      const ids: number[] = [];
      const sc = playable.filter((t) => t.providerId === "soundcloud" && t.raw);
      const scIds = sc.length ? await api.scRemember(sc.map((t) => t.raw!)) : [];
      const rest = playable.filter((t) => t.providerId !== "soundcloud");
      const restIds = rest.length ? await api.providersRemember(rest) : [];
      for (const t of playable) {
        const id = t.providerId === "soundcloud" ? scIds[sc.indexOf(t)] : restIds[rest.indexOf(t)];
        if (id != null) ids.push(id);
      }
      await get().playTracks(ids, Math.max(0, playable.indexOf(target)));
    } catch (e) {
      toast(String(e), "error", 6000);
    }
  },

  async playSc(tracks, start = 0) {
    const playable = tracks.filter((t) => t.availability === "playable" || t.availability === "preview");
    if (!playable.length) {
      toast("None of these SoundCloud tracks can be streamed here.", "error");
      return;
    }
    const target = tracks[start];
    const ids = await api.scRemember(playable);
    const idx = Math.max(0, playable.indexOf(target));
    await get().playTracks(ids, idx);
  },

  async enqueue(ids, playNext = false) {
    if (!ids.length) return;
    const s = get();
    if (!s.queue.length) return get().playTracks(ids);
    const base = s.queue.length;
    const queue = [...s.queue, ...ids];
    const newIdx = ids.map((_, i) => base + i);
    const order = [...s.order];
    order.splice(playNext ? s.pos + 1 : order.length, 0, ...newIdx);
    set({ queue, order });
    ensureTracks(ids);
    toast(playNext ? `Playing next: ${ids.length} track${ids.length > 1 ? "s" : ""}` : `Added ${ids.length} to queue`, "success", 2200);
    syncNext();
    saveSession();
  },

  async jumpTo(i) {
    if (i >= 0 && i < get().order.length) await loadAt(i, true);
  },

  removeAt(i) {
    const s = get();
    if (i === s.pos) return;
    const order = s.order.filter((_, k) => k !== i);
    set({ order, pos: i < s.pos ? s.pos - 1 : s.pos });
    syncNext();
    saveSession();
  },

  moveInQueue(from, to) {
    const s = get();
    if (from === s.pos || to <= s.pos) return;
    const order = [...s.order];
    const [x] = order.splice(from, 1);
    order.splice(to, 0, x);
    set({ order });
    syncNext();
    saveSession();
  },

  clearQueue() {
    const s = get();
    const id = currentId(s);
    if (id == null) return set({ queue: [], order: [], pos: 0 });
    set({ queue: [id], order: [0], pos: 0 });
    syncNext();
    saveSession();
  },

  async next(auto = false) {
    const s = get();
    if (!s.order.length) return;
    if (auto && s.repeat === "one") return loadAt(s.pos, true);
    // Moving on early says something about a song (used by recommendations).
    const heard = s.listened * heardSpeed(s);
    if (!auto && s.current?.source === "local" && s.listened > 1.5 && heard < Math.min(45, s.current.duration * 0.4)) api.recordSkip(s.current.id).catch(() => {});
    let ni = s.pos + 1;
    if (ni >= s.order.length) {
      if (s.repeat === "all" || !auto) ni = 0;
      else {
        flushListen();
        return;
      }
    }
    await loadAt(ni, true);
  },

  async previous() {
    const s = get();
    if (!s.order.length) return;
    if (livePosition(s) > 3) {
      get().seek(0);
      return;
    }
    await loadAt(s.pos > 0 ? s.pos - 1 : s.repeat === "all" ? s.order.length - 1 : 0, true);
  },

  async toggle() {
    const s = get();
    if (s.status.state === "stopped" && s.current) {
      // Ended or never loaded: start this track again.
      return loadAt(s.pos, true, s.status.track === s.current.id && s.status.duration && s.status.position < s.status.duration - 1 ? s.status.position : 0);
    }
    if (!s.current) {
      const ids = await api.trackIds({ sort: "title" });
      if (ids.length) return get().playTracks(ids);
      return;
    }
    const playing = await api.toggle();
    set({ status: { ...get().status, state: playing ? "playing" : "paused", position: livePosition() }, statusAt: performance.now() });
  },

  seek(secs) {
    const s = get();
    const d = s.status.duration ?? s.current?.duration ?? 0;
    const t = Math.max(0, d ? Math.min(secs, d - 0.05) : secs);
    api.seek(t);
    set({ status: { ...s.status, position: t }, statusAt: performance.now(), lastPos: t });
  },

  seekBy(delta) {
    get().seek(livePosition() + delta);
  },

  setLoop(a, b) {
    const s = get();
    const was = s.loop.a != null && s.loop.b != null;
    if (a != null && b != null && b < a) [a, b] = [b, a];
    if (a != null && b != null && b - a < 0.3) { toast("Put A and B a little further apart.", "info"); b = null; }
    set({ loop: { a, b } });
    if (!s.current) return;
    if (a != null && b != null) api.setLoop(s.current.id, [a, b]).catch(() => {});
    else if (was) api.setLoop(s.current.id, null).catch(() => {});
  },

  setParams(p) {
    if (p.speed != null) p.speed = clampSpeed(p.speed);
    set((s) => ({ params: { ...s.params, ...p } }));
    soundChosen(Object.keys(p));
    pendingParams = { ...pendingParams, ...p };
    // Coalesce slider drags to ~60 updates/s.
    if (paramTimer == null) {
      paramTimer = window.setTimeout(() => {
        const send = pendingParams;
        pendingParams = {};
        paramTimer = undefined;
        api.setParams(send).catch(() => {});
      }, 16);
    }
  },

  speedStep(up) {
    get().setParams({ speed: stepSpeed(get().params.speed, up) });
  },

  toggleShuffle() {
    const s = get();
    const shuffle = !s.shuffle;
    const curQ = s.order[s.pos] ?? 0;
    const order = shuffle ? shuffleOrder(s.queue.length, curQ) : s.queue.map((_, i) => i);
    set({ shuffle, order, pos: shuffle ? 0 : curQ });
    syncNext();
    saveSession();
  },

  cycleRepeat() {
    const r = get().repeat;
    set({ repeat: r === "off" ? "all" : r === "all" ? "one" : "off" });
    syncNext();
    saveSession();
  },

  async toggleFavourite(id) {
    const t = get().tracks[id] ?? (await api.track(id));
    if (!t) return;
    const fav = !t.favourite;
    await api.setFavourite(id, fav);
    const nt = { ...t, favourite: fav };
    set((s) => ({ tracks: { ...s.tracks, [id]: nt }, current: s.current?.id === id ? nt : s.current }));
    window.dispatchEvent(new CustomEvent("sonora:library-changed"));
  },

  async refreshTrack(id) {
    const t = await api.track(id);
    if (t) set((s) => ({ tracks: { ...s.tracks, [id]: t }, current: s.current?.id === id ? t : s.current }));
  },

  upcoming() {
    const s = get();
    return s.order.slice(s.pos + 1, s.pos + 200).map((qi) => s.tracks[s.queue[qi]]).filter(Boolean);
  },
}));

/** Re-arm (or clear) the gapless hand-over after something that affects it changed. */
export function refreshNext() {
  void syncNext();
}
