import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: [string, unknown][] = [];
const stored = new Map<number, unknown>();
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
  invoke: async (cmd: string, a: Record<string, unknown>) => {
    calls.push([cmd, a]);
    if (cmd === "song_sound_get") return stored.get(a.trackId as number) ?? null;
    if (cmd === "song_sound_set") { if (a.sound) stored.set(a.trackId as number, a.sound); else stored.delete(a.trackId as number); }
    return null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {}, emit: async () => {} }));

import type { AudioParams, HistoryEntry, Track } from "./api";
import { accentsFrom, luminance } from "./colour";
import { count } from "./format";
import { groupPlays } from "./history";
import { hubOf, hubs } from "./hubs";
import { BUILTIN_PACKS, PACK_BASE, PACK_FAMILIES, usePackUi } from "./packs";
import { quality } from "./quality";
import { forgetSound, hasOwnSound, initSongSound, quietly, soundChosen, useSoundOf } from "./songSound";
import { fromPos, snap, SNAPS, toPos } from "./speed";

describe("history", () => {
  const h = (id: number, track: number, speed: number, seconds = 60) => ({ id, playedAt: 1000 - id, seconds, speed, track: { id: track } as Track }) as HistoryEntry;
  it("folds repeats of a song at one speed into one line", () => {
    const g = groupPlays([h(1, 7, 0.85), h(2, 7, 0.85), h(3, 7, 1), h(4, 8, 1), h(5, 7, 1)]);
    expect(g.map((x) => [x.track.id, x.plays, x.seconds])).toEqual([[7, 2, 120], [7, 1, 60], [8, 1, 60], [7, 1, 60]]);
  });
});

describe("quality", () => {
  const t = (path: string, bitrate: number | null, cutoff: number | null = null) => quality({ source: "local", path, bitrate, cutoff })?.label;
  it("names the format's quality and spots converted files", () => {
    expect(t("a.flac", 900, 21000)).toBe("Lossless");
    expect(t("a.flac", 900, 16000)).toBe("Converted");
    expect(t("a.mp3", 320, 15900)).toBe("Converted");
    expect(t("a.mp3", 320, 5500)).toBe("High"); // dark music, not a bad file
    expect(t("a.mp3", 192, 16000)).toBe("Good");
    expect(t("a.mp3", 128, 16000)).toBe("Low");
    expect(t("a.mp3", null)).toBeUndefined();
  });
});

describe("speed slider", () => {
  it("has 1x in the middle and snaps gently", () => {
    expect(toPos(1)).toBe(0);
    expect(fromPos(1)).toBe(2);
    for (const s of SNAPS) expect(snap(fromPos(toPos(s) + 0.015))).toBe(s);
    expect(snap(0.92)).toBe(0.92);
    expect(snap(0.855, true)).toBe(0.86);
  });
});

describe("places", () => {
  it("shows six at most and hides pages with nothing in them", () => {
    const all = hubs({ appMode: "spotify", tiktokImport: null }, false);
    expect(all.map((h) => h.label)).toEqual(["Home", "Search", "Library", "Spotify", "Sound", "Settings"]);
    const names = (x: typeof all) => x.flatMap((h) => h.tabs.map((t) => t.label));
    expect(names(all)).not.toContain("SoundCloud");
    expect(names(all)).not.toContain("TikTok");
    expect(names(hubs({ appMode: "files", tiktokImport: {} as never }, true))).toEqual(expect.arrayContaining(["SoundCloud", "TikTok"]));
    expect(hubOf({ name: "playlist", id: 1 }, all)?.id).toBe("library");
    expect(hubOf({ name: "tiktok" }, all)?.id).toBe("library");
  });
});

describe("pack families", () => {
  it("only name packs that exist, once each", () => {
    const ids = PACK_FAMILIES.flatMap((f) => f.steps.map((s) => s[0]));
    expect(new Set(ids).size).toBe(ids.length);
    for (const id of ids) expect(BUILTIN_PACKS.some((p) => p.id === id), id).toBe(true);
  });
});

describe("cover colours", () => {
  it("stay readable under white text", () => {
    for (const c of [[250, 240, 60], [90, 255, 120], [20, 60, 200], [240, 120, 20]] as [number, number, number][]) {
      const [a] = accentsFrom(c, [200, 200, 200])!;
      expect(1.05 / (luminance(a) + 0.05)).toBeGreaterThan(4);
    }
    expect(accentsFrom([120, 120, 122], [200, 30, 30])).toBeNull();
  });
});

it("counts read naturally", () => {
  expect([count(1, "song"), count(2, "song"), count(1, "copy", "copies"), count(0, "copy", "copies")]).toEqual(["1 song", "2 songs", "1 copy", "0 copies"]);
});

describe("a sound for every song", () => {
  let p: AudioParams;
  let current: number;
  const set = (x: Partial<AudioParams>) => { p = { ...p, ...x }; soundChosen(Object.keys(x)); };
  const play = async (id: number) => { current = id; await useSoundOf(id); };
  beforeEach(() => {
    vi.useFakeTimers();
    stored.clear();
    p = { ...PACK_BASE, volume: 0.5 } as AudioParams;
    usePackUi.setState({ packId: null, intensity: 1 });
    initSongSound({ params: () => p, set, trackId: () => current, enabled: () => true }, null, null);
    for (const id of [1, 2, 3]) forgetSound(id);
  });
  it("brings back what you chose, and gives untouched songs your latest sound", async () => {
    await play(1);
    set({ speed: 0.85 });
    await vi.advanceTimersByTimeAsync(600);
    expect(hasOwnSound(1)).toBe(true);
    await play(2);
    expect(p.speed).toBe(0.85); // untouched: the latest choice
    expect(hasOwnSound(2)).toBe(false);
    set({ speed: 1.25 });
    await play(1); // leaves before the delay is over: still remembered
    expect(p.speed).toBe(0.85);
    await play(2);
    expect(p.speed).toBe(1.25);
    await play(3);
    expect(p.speed).toBe(1.25);
    expect(p.volume).toBe(0.5);
  });
  it("ignores volume and the app's own changes", async () => {
    await play(1);
    set({ volume: 0.2 });
    quietly(() => set({ speed: 1.5 }));
    await vi.advanceTimersByTimeAsync(600);
    expect(hasOwnSound(1)).toBe(false);
    expect(stored.size).toBe(0);
  });
  it("starts at the chosen start speed", async () => {
    initSongSound({ params: () => p, set, trackId: () => current, enabled: () => true }, { params: { ...PACK_BASE, speed: 1.5 }, packId: null, intensity: 1 }, 0.85);
    await play(3);
    expect(p.speed).toBe(0.85);
  });
});
