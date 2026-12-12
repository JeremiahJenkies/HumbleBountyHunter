export function fmtTime(s: number | null | undefined): string {
  if (s == null || !isFinite(s) || s < 0) return "0:00";
  const t = Math.floor(s);
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const sec = t % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}` : `${m}:${String(sec).padStart(2, "0")}`;
}

export function fmtLong(s: number): string {
  const h = Math.floor(s / 3600);
  const m = Math.round((s % 3600) / 60);
  if (h >= 24) return `${Math.floor(h / 24)} d ${h % 24} h`;
  return h > 0 ? `${h} h ${m} min` : `${m} min`;
}

export function fmtSpeed(x: number): string {
  return `${x.toFixed(2)}x`;
}

export function fmtAgo(unix: number | null | undefined): string {
  if (!unix) return "—";
  const d = Date.now() / 1000 - unix;
  if (d < 60) return "just now";
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  if (d < 86400 * 7) return `${Math.floor(d / 86400)} d ago`;
  return new Date(unix * 1000).toLocaleDateString();
}

export function fmtCount(n: number | null | undefined): string {
  if (n == null) return "—";
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}K`;
  return String(n);
}

export const SPEED_PRESETS = [0.5, 0.6, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95, 1.0, 1.05, 1.1, 1.15, 1.2, 1.25, 1.35, 1.5, 1.75, 2.0];
export const QUICK_PRESETS = [0.75, 0.85, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0];

export function stepSpeed(current: number, up: boolean): number {
  if (up) return SPEED_PRESETS.find((s) => s > current + 0.001) ?? 2.0;
  return [...SPEED_PRESETS].reverse().find((s) => s < current - 0.001) ?? 0.5;
}

export function clampSpeed(x: number): number {
  if (!isFinite(x)) return 1;
  return Math.min(2, Math.max(0.5, Math.round(x * 100) / 100));
}

/** Deterministic shuffle order that keeps `first` at the front. */
export function shuffleOrder(n: number, first: number, seed = Date.now()): number[] {
  const idx = Array.from({ length: n }, (_, i) => i).filter((i) => i !== first);
  let s = seed % 2147483647 || 1;
  for (let i = idx.length - 1; i > 0; i--) {
    s = (s * 16807) % 2147483647;
    const j = s % (i + 1);
    [idx[i], idx[j]] = [idx[j], idx[i]];
  }
  return first >= 0 && first < n ? [first, ...idx] : idx;
}

export const EQ_LABELS = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
export const EQ_PRESETS: Record<string, number[]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  "Bass boost": [6, 5, 4, 2, 0, 0, 0, 0, 0, 0],
  "Vocal": [-2, -1, 0, 2, 4, 4, 3, 1, 0, -1],
  "Treble lift": [0, 0, 0, 0, 0, 1, 2, 4, 5, 6],
  "Loudness": [5, 4, 1, 0, -1, 0, 0, 1, 4, 5],
  "Gaming footsteps": [-4, -3, -2, 0, 1, 3, 5, 5, 3, 0],
  "Night": [-2, -1, 0, 0, 1, 1, 0, -1, -3, -4],
  "Electronic": [5, 4, 1, 0, -2, 1, 0, 2, 4, 5],
};
