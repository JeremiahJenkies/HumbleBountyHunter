// Applying a pack to the player, separate from the Viral Audio page so that page can load on demand.
import { usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { BUILTIN_PACKS, packChange, usePackUi, type AudioPack } from "./packs";

export function allPacks(): AudioPack[] {
  return [...useUi.getState().settings.customPacks, ...BUILTIN_PACKS];
}

export function applyPack(pack: AudioPack, intensity = 1) {
  usePackUi.setState({ packId: pack.id, intensity });
  const { params, setParams } = usePlayer.getState();
  setParams({ ...packChange(pack, intensity, params), bypass: false });
}
