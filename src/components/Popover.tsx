// A small panel over the page, opened by a button next to it. Closes on Escape or a click outside.
import { useEffect, useRef, useState, type ReactNode } from "react";

export function Popover({ label, title, icon, active, width = 320, children, className = "" }: {
  label: string; title?: string; icon: ReactNode; active?: boolean; width?: number; className?: string; children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc); };
  }, [open]);
  return (
    <div ref={ref} className="relative">
      <button className={`icon-btn ${active ? "icon-on" : ""} ${className}`} aria-expanded={open} aria-label={label} title={title ?? label} onClick={() => setOpen((o) => !o)}>{icon}</button>
      {open && <div className="popover absolute bottom-12 right-0 z-50 rounded-2xl p-4" style={{ width }} role="dialog" aria-label={label}>{children(() => setOpen(false))}</div>}
    </div>
  );
}
