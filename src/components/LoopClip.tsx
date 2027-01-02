// A–B loop and clip export: mark a part of the song, hear it repeat without a gap, save it as a
// file with the sound that is on.
import { save } from "@tauri-apps/plugin-dialog";
import { Loader2, Repeat2, Scissors, Sparkles, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, on } from "../lib/api";
import { fmtSpeed } from "../lib/format";
import { heardSpeed, livePosition, usePlayer } from "../store/player";
import { toast } from "../store/ui";

const FORMATS = [["mp3", "MP3"], ["wav", "WAV"], ["flac", "FLAC"]] as const;

/** 1:23.4 */
function exact(s: number): string {
  const t = Math.round(s * 10) / 10;
  return `${Math.floor(t / 60)}:${(t % 60).toFixed(1).padStart(4, "0")}`;
}

/** Set A, then B, then off: what the keyboard shortcut and the first clicks do. */
export function markLoop() {
  const p = usePlayer.getState();
  if (!p.current) return;
  const at = livePosition(p);
  if (p.loop.a == null) { p.setLoop(at, null); toast("A is set. Press L again at the end of the part.", "info", 2200); }
  else if (p.loop.b == null) p.setLoop(p.loop.a, at);
  else p.setLoop(null, null);
}

export function LoopClip() {
  const current = usePlayer((s) => s.current), loop = usePlayer((s) => s.loop), setLoop = usePlayer((s) => s.setLoop);
  const speed = usePlayer(heardSpeed);
  const [open, setOpen] = useState(false);
  const [format, setFormat] = useState<(typeof FORMATS)[number][0]>("mp3");
  const [busy, setBusy] = useState<number | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc); };
  }, [open]);

  const set = loop.a != null && loop.b != null;
  const local = current?.source === "local";
  const nudge = (k: "a" | "b", d: number) => {
    const v = { ...loop, [k]: Math.max(0, Math.min(current?.duration || Infinity, loop[k]! + d * speed)) };
    setLoop(v.a, v.b);
  };
  const doExport = async () => {
    if (!current || loop.a == null || loop.b == null) return;
    const name = `${current.title}${speed !== 1 ? ` (${fmtSpeed(speed)})` : ""} clip`.replace(/[<>:"/\\|?*]/g, " ").trim();
    const path = await save({ title: "Save clip", defaultPath: `${name}.${format}`, filters: [{ name: format.toUpperCase(), extensions: [format] }] });
    if (!path) return;
    setBusy(0);
    const un = await on<number>("clip-progress", setBusy);
    try {
      await api.clipExport(current.id, loop.a, loop.b, path, format);
      toast("Clip saved", "success");
    } catch (e) {
      toast(String(e), "error", 6000);
    } finally {
      un();
      setBusy(null);
    }
  };
  const [finding, setFinding] = useState<number | null>(null);
  /** Put A and B around the chorus and jump to it. */
  const findMain = async (secs: number) => {
    if (!current) return;
    setFinding(secs);
    try {
      const [a, b] = await api.mainPart(current.id, secs);
      if (usePlayer.getState().current?.id === current.id) { setLoop(a, b); usePlayer.getState().seek(a); }
    } catch (e) { toast(String(e), "error"); } finally { setFinding(null); }
  };
  const point = (k: "a" | "b", label: string) => (
    <div className="flex items-center gap-2">
      <button className="btn h-8 w-[104px]" disabled={k === "b" && loop.a == null} onClick={() => { const at = livePosition(); k === "a" ? setLoop(at, loop.b != null && loop.b > at ? loop.b : null) : setLoop(loop.a, at); }}>{label}</button>
      <span className="flex-1 text-right font-display text-[14px] font-semibold tabular-nums">{loop[k] != null ? exact(loop[k]! / speed) : "–"}</span>
      <button className="icon-btn h-7 w-7 text-[15px]" disabled={loop[k] == null} aria-label={`${label}: 0.1 seconds earlier`} onClick={() => nudge(k, -0.1)}>−</button>
      <button className="icon-btn h-7 w-7 text-[15px]" disabled={loop[k] == null} aria-label={`${label}: 0.1 seconds later`} onClick={() => nudge(k, 0.1)}>+</button>
    </div>
  );

  return (
    <div ref={ref} className="relative">
      <button className={`icon-btn ${loop.a != null ? "icon-on" : ""}`} aria-expanded={open} aria-label="Loop a part or save a clip" title="Loop a part or save a clip (L)" onClick={() => setOpen((o) => !o)}><Repeat2 className="h-4 w-4" /></button>
      {open && (
        <div className="popover absolute bottom-12 right-0 z-50 w-[310px] rounded-2xl p-4 shadow-glass" role="dialog" aria-label="Loop and clip">
          <div className="mb-3 flex items-center justify-between">
            <span className="font-display text-[14px] font-semibold">Loop a part</span>
            {loop.a != null && <button className="chip h-6 px-2" onClick={() => setLoop(null, null)}><X className="h-3 w-3" /> Clear</button>}
          </div>
          {!current ? <p className="text-[12.5px] text-white/65">Play a song first.</p> : (
            <>
              <div className="space-y-2">{point("a", "Start here")}{point("b", "End here")}</div>
              {local && <div className="mt-3 flex items-center gap-1.5">
                <span className="mr-auto flex items-center gap-1.5 text-[12.5px] text-white/75"><Sparkles className="h-3.5 w-3.5 text-accent2" /> Find the chorus</span>
                {[15, 30, 60].map((s) => <button key={s} className="chip h-6 px-2" disabled={finding != null} onClick={() => findMain(s)}>{finding === s ? <Loader2 className="h-3 w-3 animate-spin" /> : `${s} s`}</button>)}
              </div>}
              <p className="mt-2.5 text-[12px] leading-relaxed text-white/65">{set ? `Repeating ${((loop.b! - loop.a!) / speed).toFixed(1)} seconds without a gap.` : loop.a != null ? "Now mark the end while it plays." : "Mark the start while the song plays. L does the same from the keyboard."}</p>
              <div className="mt-3 border-t border-white/[0.08] pt-3">
                <div className="mb-2 flex items-center gap-1.5">
                  <span className="mr-auto text-[13px] font-medium">Save as a clip</span>
                  {FORMATS.map(([id, l]) => <button key={id} aria-pressed={format === id} className={`chip h-6 px-2 text-[11.5px] ${format === id ? "chip-on" : ""}`} onClick={() => setFormat(id)}>{l}</button>)}
                </div>
                <button className="btn-primary w-full" disabled={!set || !local || busy != null} onClick={doExport}>
                  {busy != null ? <><Loader2 className="h-4 w-4 animate-spin" /> Saving {Math.round(busy * 100)}%</> : <><Scissors className="h-4 w-4" /> Save clip…</>}
                </button>
                <p className="mt-2 text-[12px] leading-relaxed text-white/65">{!local ? "Clips can only be made from your own files." : "With the speed and effects you hear. The song itself stays as it is."}</p>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
