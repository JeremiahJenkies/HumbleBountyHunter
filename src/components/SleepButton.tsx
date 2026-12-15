import { Moon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { sleepLabel, useSleep } from "../store/sleep";

/** Moon button with a sleep-timer menu; shows the time left while it runs. */
export function SleepButton() {
  const s = useSleep();
  const [open, setOpen] = useState(false);
  const [, force] = useState(0);
  const ref = useRef<HTMLDivElement>(null);
  const label = sleepLabel(s);
  useEffect(() => {
    if (!s.endsAt) return;
    const id = window.setInterval(() => force((x) => x + 1), 15_000);
    return () => window.clearInterval(id);
  }, [s.endsAt]);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, [open]);
  const pick = (v: number | "track" | null) => { s.set(v); setOpen(false); };
  return (
    <div ref={ref} className="relative">
      <button className={`icon-btn ${label ? "w-auto gap-1.5 px-2.5 text-accent2" : ""}`} aria-label="Sleep timer" aria-expanded={open} title={label ? `Sleep timer: ${label}` : "Sleep timer"} onClick={() => setOpen((o) => !o)}>
        <Moon className="h-4 w-4" />
        {label && <span className="text-[11.5px] font-medium tabular-nums">{label}</span>}
      </button>
      {open && (
        <div role="menu" className="glass-strong absolute right-0 top-full z-50 mt-2 w-52 rounded-2xl border border-white/10 p-1.5 shadow-2xl">
          <div className="px-3 pb-1 pt-1.5 text-[10.5px] font-semibold uppercase tracking-wider text-white/35">Sleep timer · fades out</div>
          {[15, 30, 45, 60, 90].map((m) => (
            <button key={m} role="menuitem" className="flex w-full items-center rounded-xl px-3 py-2 text-left text-[13px] text-white/80 hover:bg-white/[0.07]" onClick={() => pick(m)}>{m} minutes</button>
          ))}
          <button role="menuitem" className="flex w-full items-center rounded-xl px-3 py-2 text-left text-[13px] text-white/80 hover:bg-white/[0.07]" onClick={() => pick("track")}>End of this song</button>
          {label && <button role="menuitem" className="mt-1 flex w-full items-center rounded-xl px-3 py-2 text-left text-[13px] text-rose-300 hover:bg-rose-500/10" onClick={() => pick(null)}>Turn off</button>}
        </div>
      )}
    </div>
  );
}
