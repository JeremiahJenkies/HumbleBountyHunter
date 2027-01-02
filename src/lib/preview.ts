import { useEffect, useRef, useState } from "react";
import { usePlayer } from "../store/player";
import { toast } from "../store/ui";

/** Listen before downloading: streams the file as it is. */
export function usePreview() {
  const [url, setUrl] = useState<string | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);
  const stop = () => { audio.current?.pause(); if (audio.current) audio.current.src = ""; audio.current = null; setUrl(null); };
  useEffect(() => {
    // The player and a preview never play over each other.
    const un = usePlayer.subscribe((s, was) => { if (audio.current && s.status.state === "playing" && was.status.state !== "playing") stop(); });
    return () => { un(); stop(); };
  }, []);
  const toggle = (u: string) => {
    if (url === u) { stop(); return; }
    stop();
    const p = usePlayer.getState();
    if (p.status.state === "playing") p.toggle();
    const a = new Audio(u);
    a.volume = Math.min(1, p.params.muted ? 0 : p.params.volume);
    a.onended = stop;
    a.onerror = () => { if (audio.current === a) { stop(); toast("That song can't be previewed. You can still download it.", "info"); } };
    audio.current = a;
    setUrl(u);
    a.play().catch(() => {});
  };
  return { url, toggle };
}
