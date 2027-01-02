// Listening history, readable: a song on repeat is one line with a count, not a screenful.
import type { HistoryEntry } from "./api";

export interface HistoryLine { key: number; track: HistoryEntry["track"]; speed: number; plays: number; seconds: number; playedAt: number }

/** Newest first in, newest first out. Same song at the same speed in a row becomes one line. */
export function groupPlays(list: HistoryEntry[]): HistoryLine[] {
  const out: HistoryLine[] = [];
  for (const h of list) {
    const last = out[out.length - 1];
    if (last && last.track.id === h.track.id && Math.abs(last.speed - h.speed) < 0.005) {
      last.plays++;
      last.seconds += h.seconds;
    } else out.push({ key: h.id, track: h.track, speed: h.speed, plays: 1, seconds: h.seconds, playedAt: h.playedAt });
  }
  return out;
}
