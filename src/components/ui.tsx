// Shared building blocks.
import { AnimatePresence, motion } from "framer-motion";
import { AlertCircle, CheckCircle2, ChevronLeft, ChevronRight, Info, Music2, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { artSrc, thumbSrc } from "../lib/api";
import { useUi } from "../store/ui";

export function Slider({
  value, min, max, step = 0.01, onChange, onCommit, className = "", vertical = false, label, disabled,
}: {
  value: number; min: number; max: number; step?: number; onChange: (v: number) => void; onCommit?: (v: number) => void;
  className?: string; vertical?: boolean; label: string; disabled?: boolean;
}) {
  const fill = ((value - min) / (max - min)) * 100;
  return (
    <input
      type="range"
      aria-label={label}
      className={`slider ${vertical ? "vertical-slider" : ""} ${className}`}
      min={min}
      max={max}
      step={step}
      value={value}
      disabled={disabled}
      style={{ ["--fill" as string]: `${fill}%` }}
      onChange={(e) => onChange(parseFloat(e.target.value))}
      onPointerUp={(e) => onCommit?.(parseFloat((e.target as HTMLInputElement).value))}
      onKeyUp={(e) => onCommit?.(parseFloat((e.target as HTMLInputElement).value))}
    />
  );
}

export function Toggle({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      role="switch"
      aria-checked={on}
      aria-label={label}
      onClick={() => onChange(!on)}
      className={`relative h-6 w-11 shrink-0 rounded-full transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60 ${
        on ? "bg-gradient-to-r from-accent to-accent2" : "bg-white/12 bg-white/[0.12]"
      }`}
    >
      <span className={`absolute top-0.5 h-5 w-5 rounded-full bg-white shadow transition-all ${on ? "left-[22px]" : "left-0.5"}`} />
    </button>
  );
}

/** Album artwork with a generated gradient fallback so nothing ever looks empty. */
export function Artwork({ src, title, size = 48, className = "", rounded = "rounded-lg", full = false }: { src?: string | null; title?: string | null; size?: number | string; className?: string; rounded?: string; full?: boolean }) {
  // 0 = thumbnail, 1 = full image (thumbnail failed), 2 = placeholder.
  const [stage, setStage] = useState(full ? 1 : 0);
  useEffect(() => setStage(full ? 1 : 0), [src, full]);
  const url = stage === 0 ? thumbSrc(src, typeof size === "number" ? size : 768) : stage === 1 ? artSrc(src) : null;
  const setFailed = () => setStage((s) => s + 1);
  const hue = hashHue(title ?? "");
  // Fluid covers take their height from the width: a percentage height would stretch them to
  // whatever box they sit in.
  const style: CSSProperties = typeof size === "number" ? { width: size, height: size } : { width: size, aspectRatio: "1" };
  const tint = `linear-gradient(135deg, hsl(${hue} 60% 42%), hsl(${(hue + 60) % 360} 65% 28%))`;
  return url ? (
    <img src={url} alt="" draggable={false} loading="lazy" decoding="async" onError={setFailed} onLoad={(e) => { e.currentTarget.style.backgroundImage = ""; }} className={`${rounded} object-cover shrink-0 bg-white/5 ${className}`} style={{ ...style, backgroundImage: tint }} />
  ) : (
    <div
      className={`${rounded} shrink-0 grid place-items-center ${className}`}
      style={{ ...style, background: tint }}
    >
      <Music2 className="text-white/70" style={{ width: "36%", height: "36%" }} />
    </div>
  );
}

export function hashHue(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) % 360;
  return (h + 250) % 360;
}

export function Toasts() {
  const toasts = useUi((s) => s.toasts);
  return createPortal(
    <div className="pointer-events-none fixed right-7 top-[68px] z-[100] flex w-[360px] flex-col gap-2">
      <AnimatePresence>
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            layout
            initial={{ opacity: 0, y: -10, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 20 }}
            transition={{ duration: 0.18 }}
            className="glass-strong pointer-events-auto flex items-start gap-3 rounded-2xl px-4 py-3 text-[13px] text-white/90 shadow-glass"
            role="status"
          >
            {t.kind === "error" ? <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-400" /> : t.kind === "success" ? <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" /> : <Info className="mt-0.5 h-4 w-4 shrink-0 text-accent2" />}
            <span className="leading-snug">{t.text}</span>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>,
    document.body,
  );
}

export function Modal({ open, onClose, title, children, width = 440 }: { open: boolean; onClose: () => void; title: string; children: ReactNode; width?: number }) {
  useEffect(() => {
    if (!open) return;
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [open, onClose]);
  return createPortal(
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-0 z-[90] grid place-items-center bg-black/55 backdrop-blur-sm" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onMouseDown={onClose}>
          <motion.div
            role="dialog"
            aria-label={title}
            className="glass-strong rounded-3xl p-6 shadow-glass"
            style={{ width }}
            initial={{ y: 16, scale: 0.98, opacity: 0 }}
            animate={{ y: 0, scale: 1, opacity: 1 }}
            exit={{ y: 8, opacity: 0 }}
            transition={{ duration: 0.18 }}
            onMouseDown={(e) => e.stopPropagation()}
          >
            <div className="mb-4 flex items-center justify-between">
              <h2 className="font-display text-[17px] font-semibold">{title}</h2>
              <button className="icon-btn -mr-2" onClick={onClose} aria-label="Close"><X className="h-4 w-4" /></button>
            </div>
            {children}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}

export interface MenuItem { label: string; icon?: ReactNode; onClick?: () => void; danger?: boolean; divider?: boolean; disabled?: boolean }

/** Right-click / overflow menu positioned at the pointer and kept inside the window. */
export function ContextMenu({ at, items, onClose }: { at: { x: number; y: number } | null; items: MenuItem[]; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState(at);
  useEffect(() => {
    if (!at) return;
    const el = ref.current;
    const w = el?.offsetWidth ?? 220;
    const h = el?.offsetHeight ?? 200;
    setPos({ x: Math.min(at.x, window.innerWidth - w - 8), y: Math.min(at.y, window.innerHeight - h - 8) });
    const close = () => onClose();
    window.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", close);
    };
  }, [at, onClose]);
  if (!at) return null;
  return createPortal(
    <div
      ref={ref}
      className="glass-strong fixed z-[95] min-w-[220px] rounded-2xl p-1.5 shadow-glass"
      style={{ left: pos?.x ?? at.x, top: pos?.y ?? at.y }}
      onMouseDown={(e) => e.stopPropagation()}
      role="menu"
    >
      {items.map((it, i) =>
        it.divider ? (
          <div key={i} className="my-1 h-px bg-white/[0.07]" />
        ) : (
          <button
            key={i}
            role="menuitem"
            disabled={it.disabled}
            className={`flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-[13px] transition disabled:opacity-35 ${it.danger ? "text-rose-300 hover:bg-rose-500/15" : "text-white/85 hover:bg-white/[0.08]"}`}
            onClick={() => {
              onClose();
              it.onClick?.();
            }}
          >
            <span className="grid w-4 place-items-center text-white/[0.72]">{it.icon}</span>
            {it.label}
          </button>
        ),
      )}
    </div>,
    document.body,
  );
}

export function Empty({ icon, title, body, action }: { icon: ReactNode; title: string; body?: string; action?: ReactNode }) {
  return (
    <div className="grid place-items-center py-20 text-center">
      <div className="mb-4 grid h-16 w-16 place-items-center rounded-2xl bg-gradient-to-br from-accent/25 to-accent2/15 text-accent2">{icon}</div>
      <h3 className="font-display text-[17px] font-semibold">{title}</h3>
      {body && <p className="mt-1.5 max-w-sm text-[13px] text-white/70">{body}</p>}
      {action && <div className="mt-5">{action}</div>}
    </div>
  );
}

export function PageHeader({ title, subtitle, children }: { title: string; subtitle?: ReactNode; children?: ReactNode }) {
  return (
    <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div>
        <h1 className="font-display text-[30px] font-semibold leading-tight tracking-tight">{title}</h1>
        {subtitle && <div className="mt-1 text-[13px] text-white/70">{subtitle}</div>}
      </div>
      <div className="flex flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}

export function Badge({ children, tone = "neutral", title }: { children: ReactNode; tone?: "neutral" | "accent" | "warn" | "bad" | "sc" | "good" | "violet"; title?: string }) {
  const tones = {
    good: "bg-emerald-400/10 text-emerald-300 border-emerald-400/25",
    violet: "bg-violet-400/10 text-violet-200 border-violet-400/25",
    neutral: "bg-white/[0.06] text-white/60 border-white/[0.08]",
    accent: "bg-accent/15 text-accent2 border-accent/25",
    warn: "bg-amber-400/10 text-amber-300 border-amber-400/20",
    bad: "bg-rose-500/10 text-rose-300 border-rose-500/20",
    sc: "bg-orange-500/10 text-orange-300 border-orange-500/25",
  };
  return <span title={title} className={`inline-flex items-center gap-1 rounded-md border px-1.5 py-px text-[11.5px] font-semibold uppercase tracking-wide ${tones[tone]}`}>{children}</span>;
}

/** How good a file is, in one word (details on hover). */
export function QualityBadge({ q }: { q: import("../lib/quality").Quality }) {
  const c = { good: "text-emerald-300", neutral: "text-white/70", warn: "text-amber-300", bad: "text-rose-300" }[q.tone];
  return <span title={q.title} className={`text-[12px] font-medium ${c}`}>{q.label}</span>;
}

/** A horizontal shelf with arrow buttons that appear on hover when there is more to see. */
export function ScrollRow({ className = "", children }: { className?: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ l: false, r: false });
  const update = () => {
    const el = ref.current;
    if (el) setEdges({ l: el.scrollLeft > 4, r: el.scrollLeft + el.clientWidth < el.scrollWidth - 4 });
  };
  useEffect(() => {
    update();
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const by = (dir: number) => ref.current?.scrollBy({ left: dir * ref.current.clientWidth * 0.8, behavior: "smooth" });
  return (
    <div className="group/row relative">
      <div ref={ref} onScroll={update} className={`no-scrollbar ${className}`}>{children}</div>
      {edges.l && <button aria-label="Scroll left" onClick={() => by(-1)} className="row-arrow left-0"><ChevronLeft className="h-5 w-5" /></button>}
      {edges.r && <button aria-label="Scroll right" onClick={() => by(1)} className="row-arrow right-0"><ChevronRight className="h-5 w-5" /></button>}
    </div>
  );
}
