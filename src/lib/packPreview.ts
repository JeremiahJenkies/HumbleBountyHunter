// Hear an Audio Pack while the pointer rests on it, and get your own sound back when it leaves.
import type { AudioParams } from "./api";
import { PACK_KEYS, packParams, type AudioPack } from "./packs";
import { quietly } from "./songSound";
import { usePlayer } from "../store/player";

const KEYS = [...PACK_KEYS, "eq", "eqEnabled", "eqParametric", "bypass"] as (keyof AudioParams)[];
let saved: Partial<AudioParams> | null = null;
let timer: number | undefined;

export const previewing = () => saved != null;

export function startPreview(pack: AudioPack, intensity = 1) {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => {
    const p = usePlayer.getState();
    if (p.status.state !== "playing" || p.info?.locked) return;
    saved ??= Object.fromEntries(KEYS.map((k) => [k, p.params[k]]));
    quietly(() => p.setParams({ ...packParams(pack, intensity), ...(pack.eq ? { eq: pack.eq, eqEnabled: true, eqParametric: false } : {}), bypass: false }));
  }, 320);
}

/** Back to the sound from before. Also call this right before applying a pack for real. */
export function stopPreview() {
  window.clearTimeout(timer);
  if (!saved) return;
  const back = saved;
  saved = null;
  quietly(() => usePlayer.getState().setParams(back));
}
