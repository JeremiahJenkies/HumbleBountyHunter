// Every song remembers the sound you gave it: speed, pitch, effects and Audio Pack. A song you
// haven't touched plays with the sound you chose last. Playlists with a linked sound keep it.
import { api, type AudioParams } from "./api";
import { PACK_KEYS, playlistSoundOn, usePackUi } from "./packs";

export interface SongSound { params: Partial<AudioParams>; packId: string | null; intensity: number }

type Hooks = { params: () => AudioParams; set: (p: Partial<AudioParams>) => void; trackId: () => number | null; enabled: () => boolean };
let hooks: Hooks | null = null;
/** The sound for songs without their own: whatever was chosen last. */
let base: SongSound | null = null;
/** Changes made by the app itself (not the listener) aren't remembered. */
let quiet = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
let due: { id: number | null; sound: SongSound } | null = null;
const listeners = new Set<() => void>();
const known = new Map<number, SongSound | null>();

const changed = () => listeners.forEach((f) => f());
export const onSongSound = (f: () => void) => { listeners.add(f); return () => { listeners.delete(f); }; };

function snapshot(p: AudioParams): SongSound {
  const { packId, intensity } = usePackUi.getState();
  return { params: Object.fromEntries(PACK_KEYS.map((k) => [k, p[k]])), packId, intensity };
}
export function sameSound(a: Partial<AudioParams>, b: Partial<AudioParams>): boolean {
  return PACK_KEYS.every((k) => {
    const x = a[k], y = b[k];
    return typeof x === "number" && typeof y === "number" ? Math.abs(x - y) <= Math.max(1e-3, Math.abs(y) * 1e-3) : x === y;
  });
}

/** `saved` is the general sound from last time; a fresh start uses the chosen start speed. */
export function initSongSound(h: Hooks, saved: SongSound | null, startSpeed: number | null) {
  hooks = h;
  base = saved?.params ? { ...saved, params: { ...saved.params, ...(startSpeed != null ? { speed: startSpeed } : {}) } } : snapshot(h.params());
}

/** Is the app itself changing the sound right now? */
export const isQuiet = () => quiet > 0;

/** Run `f` without its sound changes counting as the listener's choice. */
export function quietly<T>(f: () => T): T {
  quiet++;
  try { return f(); } finally { quiet--; }
}

function flush() {
  clearTimeout(timer);
  timer = undefined;
  if (!due) return;
  const { id, sound } = due;
  due = null;
  base = sound;
  api.setSetting("baseSound", sound).catch(() => {});
  if (id != null) {
    known.set(id, sound);
    api.songSoundSet(id, sound).catch(() => {});
    changed();
  }
}

/** The listener changed the sound (slider, pack, shortcut, phone). */
export function soundChosen(keys?: string[]) {
  if (quiet || !hooks || !hooks.enabled() || playlistSoundOn()) return;
  if (keys && !keys.some((k) => (PACK_KEYS as string[]).includes(k))) return;
  due = { id: hooks.trackId(), sound: snapshot(hooks.params()) };
  clearTimeout(timer);
  timer = setTimeout(() => {
    // Take the values once they have settled (packs set their name a moment later).
    if (due && hooks && hooks.trackId() === due.id) due.sound = snapshot(hooks.params());
    flush();
  }, 500);
}

/** Put a song's own sound on, just before it plays. `speed` replaces its speed (Match my speed). */
export async function useSoundOf(id: number, speed: number | null = null): Promise<void> {
  flush();
  if (!hooks) return;
  if (!hooks.enabled() || playlistSoundOn()) {
    const h = hooks;
    if (speed != null && Math.abs(h.params().speed - speed) > 1e-3) quietly(() => h.set({ speed }));
    return;
  }
  let own = known.get(id);
  if (own === undefined) {
    own = (await api.songSoundGet(id).catch(() => null)) ?? null;
    if (known.size > 500) known.clear();
    known.set(id, own);
  }
  const found = own ?? base;
  const want = found && speed != null ? { ...found, params: { ...found.params, speed } } : found;
  changed();
  if (!want || sameSound(want.params, hooks.params())) return;
  usePackUi.setState({ packId: want.packId, intensity: want.intensity });
  const h = hooks;
  quietly(() => h.set(want.params));
}

/** Does this song have its own sound? */
export function hasOwnSound(id: number | null | undefined): boolean {
  return id != null && !!known.get(id);
}
export function forgetSound(id: number) {
  due = null;
  known.set(id, null);
  api.songSoundSet(id, null).catch(() => {});
  changed();
}
export function forgetAllSounds() {
  due = null;
  known.clear();
  changed();
}
