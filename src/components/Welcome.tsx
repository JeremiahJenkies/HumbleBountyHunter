// First start: how do you want to listen? Both stay available later in Settings → Sources.
import { FolderTree, Music2 } from "lucide-react";
import { useUi } from "../store/ui";
import { Logo } from "./Chrome";

export function Welcome() {
  const { setSetting, go } = useUi();
  const choose = (mode: "files" | "spotify") => { setSetting("appMode", mode); go({ name: mode === "spotify" ? "spotify" : "getmusic" }); };
  const card = "glass group flex flex-col items-start rounded-3xl p-7 text-left transition hover:border-white/25 focus-visible:border-white/40";
  return (
    <div className="app-bg absolute inset-0 z-[100] grid place-items-center overflow-y-auto p-10 pt-16">
      <div className="w-full max-w-3xl">
        <Logo size={52} />
        <h1 className="mt-5 font-display text-[32px] font-semibold tracking-tight">How do you want to listen?</h1>
        <p className="mt-2 text-[14px] text-white/[0.72]">Pick one to start with. You can switch whenever you like in Settings.</p>
        <div className="mt-8 grid gap-4 sm:grid-cols-2">
          <button className={card} data-mode="files" onClick={() => choose("files")}>
            <FolderTree className="h-7 w-7 text-accent2" />
            <span className="mt-5 font-display text-[19px] font-semibold">My own music</span>
            <span className="mt-2 text-[13px] leading-relaxed text-white/[0.72]">Download free music, convert and organise your files, and use everything: slowed, sped up, Audio Packs, equalizer and effects.</span>
          </button>
          <button className={card} data-mode="spotify" onClick={() => choose("spotify")}>
            <Music2 className="h-7 w-7 text-accent2" />
            <span className="mt-5 font-display text-[19px] font-semibold">My Spotify</span>
            <span className="mt-2 text-[13px] leading-relaxed text-white/[0.72]">Connect your Premium account and play your playlists, albums and liked songs. Spotify doesn't allow speed changes or effects.</span>
          </button>
        </div>
      </div>
    </div>
  );
}
