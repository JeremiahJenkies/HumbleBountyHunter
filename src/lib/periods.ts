// Calendar periods in the listener's local time, for stats and Wrapped.
export type PeriodKind = "week" | "month" | "year";

export interface Period { kind: PeriodKind; start: Date; end: Date; complete: boolean; key: string; label: string }

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

function startOf(kind: PeriodKind, d: Date): Date {
  if (kind === "year") return new Date(d.getFullYear(), 0, 1);
  if (kind === "month") return new Date(d.getFullYear(), d.getMonth(), 1);
  const s = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const dow = (s.getDay() + 6) % 7; // Monday = 0
  s.setDate(s.getDate() - dow);
  return s;
}

function next(kind: PeriodKind, d: Date): Date {
  if (kind === "year") return new Date(d.getFullYear() + 1, 0, 1);
  if (kind === "month") return new Date(d.getFullYear(), d.getMonth() + 1, 1);
  const n = new Date(d);
  n.setDate(n.getDate() + 7);
  return n;
}

function isoWeek(d: Date): [number, number] {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  const day = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - day);
  const y = t.getUTCFullYear();
  return [y, Math.ceil(((t.getTime() - Date.UTC(y, 0, 1)) / 86400000 + 1) / 7)];
}

/** `offset` 0 = the current (unfinished) period, 1 = the last complete one, 2 = the one before… */
export function period(kind: PeriodKind, offset = 1, now = new Date()): Period {
  let start = startOf(kind, now);
  for (let i = 0; i < offset; i++) start = startOf(kind, new Date(start.getTime() - 86400000));
  const end = next(kind, start);
  const [wy, wn] = isoWeek(start);
  const key = kind === "year" ? `${start.getFullYear()}` : kind === "month" ? `${start.getFullYear()}-${String(start.getMonth() + 1).padStart(2, "0")}` : `${wy}-W${String(wn).padStart(2, "0")}`;
  const last = new Date(end.getTime() - 86400000);
  const label = kind === "year" ? `${start.getFullYear()}` : kind === "month" ? `${MONTHS[start.getMonth()]} ${start.getFullYear()}`
    : `${start.getDate()} ${MONTHS[start.getMonth()].slice(0, 3)} – ${last.getDate()} ${MONTHS[last.getMonth()].slice(0, 3)}`;
  return { kind, start, end, complete: end.getTime() <= now.getTime(), key, label };
}

export const toUnix = (d: Date) => Math.floor(d.getTime() / 1000);
/** Minutes east of UTC (the backend's convention). */
export const tzOffsetMin = () => -new Date().getTimezoneOffset();
