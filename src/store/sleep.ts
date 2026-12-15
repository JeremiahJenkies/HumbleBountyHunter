import { create } from "zustand";
import { toast } from "./ui";

/** Sleep timer: stop after a while (fading out over the last 30 s) or at the end of the song. */
interface SleepState {
  /** When playback stops (ms since epoch), or null. */
  endsAt: number | null;
  /** Stop when the current song finishes. */
  afterTrack: boolean;
  set(minutes: number | "track" | null): void;
}

const FADE_MS = 30_000;
let timer = 0;
let baseVolume: number | null = null;

export const useSleep = create<SleepState>((set) => ({
  endsAt: null,
  afterTrack: false,
  set(minutes) {
    window.clearInterval(timer);
    restoreVolume();
    if (minutes === null) {
      set({ endsAt: null, afterTrack: false });
      void syncGapless();
      return;
    }
    if (minutes === "track") {
      set({ endsAt: null, afterTrack: true });
      toast("Sleep timer: stopping after this song", "info", 2500);
      void syncGapless();
      return;
    }
    set({ endsAt: Date.now() + minutes * 60_000, afterTrack: false });
    toast(`Sleep timer: ${minutes} min`, "info", 2500);
    timer = window.setInterval(tick, 500);
  },
}));

async function player() {
  return (await import("./player")).usePlayer.getState();
}

/** Don't hand over gaplessly into the next song when stopping after this one. */
async function syncGapless() {
  const { refreshNext } = await import("./player");
  refreshNext();
}

function restoreVolume() {
  if (baseVolume == null) return;
  const v = baseVolume;
  baseVolume = null;
  void player().then((p) => p.setParams({ volume: v }));
}

async function tick() {
  const { endsAt } = useSleep.getState();
  if (endsAt == null) return;
  const p = await player();
  const left = endsAt - Date.now();
  if (left <= 0) {
    window.clearInterval(timer);
    if (p.status.state === "playing") await p.toggle();
    // Paused now: put the volume back for next time.
    window.setTimeout(restoreVolume, 600);
    useSleep.setState({ endsAt: null });
    toast("Sleep timer: playback stopped. Good night.", "info", 4000);
    return;
  }
  if (left < FADE_MS && p.status.state === "playing") {
    if (baseVolume == null) baseVolume = p.params.volume;
    const k = left / FADE_MS;
    p.setParams({ volume: baseVolume * k * k });
  }
}

/** Called by the player when a song ends: true means "stop here". */
export function consumeStopAfterTrack(): boolean {
  if (!useSleep.getState().afterTrack) return false;
  useSleep.setState({ afterTrack: false });
  toast("Sleep timer: playback stopped. Good night.", "info", 4000);
  return true;
}

export function sleepLabel(s: { endsAt: number | null; afterTrack: boolean }, now = Date.now()): string | null {
  if (s.afterTrack) return "End of song";
  if (s.endsAt == null) return null;
  const m = Math.max(0, Math.ceil((s.endsAt - now) / 60_000));
  return m >= 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${m} min`;
}
