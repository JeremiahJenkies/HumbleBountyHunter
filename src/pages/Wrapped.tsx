// Wrapped: your week, month or year in music, from your real listening history only.
import { Clock3, Disc3, Flame, Gauge, Headphones, Play, Sparkles, Trophy } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api, type ListeningSummary } from "../lib/api";
import { count, fmtSpeed } from "../lib/format";
import { BUILTIN_PACKS, type AudioPack } from "../lib/packs";
import { period, toUnix, tzOffsetMin, type PeriodKind } from "../lib/periods";
import { usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { Artwork, Empty, PageHeader } from "../components/ui";
import { applyPack } from "../lib/applyPack";

const OPTIONS: { kind: PeriodKind; offset: number; label: string }[] = [
  { kind: "week", offset: 1, label: "Last week" },
  { kind: "month", offset: 1, label: "Last month" },
  { kind: "year", offset: 1, label: "Last year" },
  { kind: "week", offset: 0, label: "This week so far" },
  { kind: "month", offset: 0, label: "This month so far" },
  { kind: "year", offset: 0, label: "This year so far" },
];

const hourLabel = (h: number) => `${((h + 11) % 12) + 1}${h < 12 ? "am" : "pm"}`;
const mins = (m: number) => (m >= 600 ? `${Math.round(m).toLocaleString()}` : m.toFixed(m < 10 ? 1 : 0));

/** Packs to try next: same category as your favourites, or matching how you like your speed. */
function recommendPacks(s: ListeningSummary, all: AudioPack[]): AudioPack[] {
  const used = new Set(s.topPacks.map((p) => p.item));
  const cats = new Set(s.topPacks.map((p) => all.find((x) => x.id === p.item)?.category).filter(Boolean));
  if (!cats.size && s.favouriteSpeed != null) cats.add(s.favouriteSpeed < 0.97 ? "Slowed & Aesthetic" : s.favouriteSpeed > 1.03 ? "Fast & Energetic" : "Audio Enhancement");
  if (!cats.size) cats.add("Slowed & Aesthetic");
  return all.filter((p) => cats.has(p.category) && !used.has(p.id)).slice(0, 4);
}

function Stat({ icon, label, value, sub }: { icon: ReactNode; label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="glass rounded-3xl p-5">
      <div className="flex items-center gap-2 text-[12px] uppercase tracking-wider text-white/65">{icon}{label}</div>
      <div className="mt-2 font-display text-[30px] font-semibold leading-tight grad-text">{value}</div>
      {sub && <div className="mt-1 text-[12.5px] text-white/70">{sub}</div>}
    </div>
  );
}

export function WrappedPage() {
  const [opt, setOpt] = useState(0);
  const [data, setData] = useState<ListeningSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const { settings, setSetting } = useUi();
  const play = usePlayer((s) => s.playTracks);
  const o = OPTIONS[opt];
  const p = useMemo(() => period(o.kind, o.offset), [opt]);
  const packs = useMemo(() => [...settings.customPacks, ...BUILTIN_PACKS], [settings.customPacks]);

  useEffect(() => {
    setLoading(true);
    api.listeningSummary(toUnix(p.start), toUnix(p.end), tzOffsetMin()).then(setData).finally(() => setLoading(false));
    if (p.complete && p.kind === "week" && settings.wrappedSeen !== p.key) setSetting("wrappedSeen", p.key);
  }, [p.key]);

  const packName = (id: string) => packs.find((x) => x.id === id)?.name ?? id;
  const s = data;
  const top = s?.topTracks[0];
  const artist = s?.topArtists[0];
  const maxHour = Math.max(1, ...(s?.byHour ?? [0]));
  const recPacks = s ? recommendPacks(s, packs) : [];

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Wrapped" subtitle={`${p.label}${p.complete ? "" : " (so far)"} · from what you actually played in HumbleBountyHunter`} />
      <div className="mb-6 flex flex-wrap gap-1.5">
        {OPTIONS.map((x, i) => <button key={x.label} className={`chip ${opt === i ? "chip-on" : ""}`} onClick={() => setOpt(i)}>{x.label}</button>)}
      </div>

      {loading && !s && <div className="h-40 animate-pulse rounded-3xl bg-white/[0.04]" />}
      {s && s.plays === 0 && <Empty icon={<Headphones className="h-7 w-7" />} title="No listening in this period" body="Play some music and your Wrapped builds itself." />}

      {s && s.plays > 0 && (
        <>
          {/* Hero */}
          <div className="relative mb-5 overflow-hidden rounded-[32px] p-8" style={{ background: "linear-gradient(135deg, rgb(var(--accent) / 0.55), rgb(var(--accent2) / 0.35) 55%, rgba(10,14,30,0.6))" }}>
            <div className="pointer-events-none absolute -right-10 -top-16 h-72 w-72 rounded-full bg-white/10 blur-3xl" />
            <div className="relative grid items-center gap-8 md:grid-cols-[1fr_auto]">
              <div>
                <div className="text-[13px] font-semibold uppercase tracking-[0.2em] text-white/70">Your {p.kind} in music</div>
                <div className="mt-2 font-display text-[64px] font-bold leading-none">{mins(s.minutes)}</div>
                <div className="mt-1 text-[16px] text-white/80">minutes listened · {count(s.tracks, "song")} · {count(s.artists, "artist")}</div>
                <div className="mt-4 flex flex-wrap gap-2 text-[12.5px]">
                  <span className="rounded-full bg-black/25 px-3 py-1">{s.daysListened} day{s.daysListened === 1 ? "" : "s"} listening</span>
                  {s.longestStreak > 1 && <span className="rounded-full bg-black/25 px-3 py-1">{s.longestStreak}-day streak</span>}
                  {s.newDiscoveries > 0 && <span className="rounded-full bg-black/25 px-3 py-1">{count(s.newDiscoveries, "new discovery", "new discoveries")}</span>}
                </div>
              </div>
              {top && (
                <button className="group w-[220px] text-left" onClick={() => play([top.item.id], 0)}>
                  <div className="relative"><Artwork src={top.item.artwork} title={top.item.title} size={220} rounded="rounded-3xl" className="shadow-2xl" />
                    <span className="absolute bottom-3 right-3 grid h-11 w-11 place-items-center rounded-full bg-white text-ink-900 opacity-0 transition group-hover:opacity-100"><Play className="ml-0.5 h-5 w-5" fill="currentColor" /></span></div>
                  <div className="mt-3 text-[11.5px] uppercase tracking-wider text-white/60">Top song</div>
                  <div className="truncate font-display text-[17px] font-semibold">{top.item.title}</div>
                  <div className="truncate text-[13px] text-white/70">{top.item.artist ?? top.item.scUser ?? "Unknown artist"} · {mins(top.minutes)} min</div>
                </button>
              )}
            </div>
          </div>

          <div className="mb-5 grid gap-4 md:grid-cols-4">
            <Stat icon={<Trophy className="h-3.5 w-3.5" />} label="Your #1 artist" value={artist?.item.name ?? "—"} sub={artist ? `${Math.round(artist.item.share * 100)}% of your listening · ${mins(artist.minutes)} min` : undefined} />
            <Stat icon={<Gauge className="h-3.5 w-3.5" />} label="Favourite speed" value={s.favouriteSpeed != null ? fmtSpeed(s.favouriteSpeed) : "—"} sub={`${Math.round(s.alteredSpeedShare * 100)}% of listening at a changed speed`} />
            <Stat icon={<Sparkles className="h-3.5 w-3.5" />} label="Top Audio Pack" value={s.topPacks[0] ? packName(s.topPacks[0].item) : "None"} sub={s.topPacks[0] ? `${mins(s.topPacks[0].minutes)} min with it on` : "You mostly listened to the original sound"} />
            <Stat icon={<Clock3 className="h-3.5 w-3.5" />} label="Peak listening" value={s.peakHour != null ? hourLabel(s.peakHour) : "—"} sub={s.topGenres[0] ? `Top genre: ${s.topGenres[0].item}` : undefined} />
          </div>

          <div className="mb-5 grid gap-5 lg:grid-cols-2">
            <div className="glass rounded-3xl p-6">
              <h2 className="section-title mb-3">Top songs</h2>
              {s.topTracks.slice(0, 5).map((t, i) => (
                <button key={t.item.id} className="flex w-full items-center gap-3 rounded-xl px-2 py-1.5 text-left hover:bg-white/[0.04]" onClick={() => play(s.topTracks.map((x) => x.item.id), i)}>
                  <span className="w-5 text-right font-display text-[15px] font-semibold text-white/65">{i + 1}</span>
                  <Artwork src={t.item.artwork} title={t.item.title} size={40} rounded="rounded-lg" />
                  <span className="min-w-0 flex-1"><span className="block truncate text-[13.5px] font-medium">{t.item.title}</span><span className="block truncate text-[12px] text-white/65">{t.item.artist ?? t.item.scUser ?? "Unknown artist"}</span></span>
                  <span className="text-[12px] tabular-nums text-white/65">{mins(t.minutes)} min · {t.plays}×</span>
                </button>
              ))}
            </div>
            <div className="glass rounded-3xl p-6">
              <h2 className="section-title mb-3">Top artists</h2>
              {s.topArtists.slice(0, 5).map((a, i) => (
                <div key={a.item.name} className="flex items-center gap-3 px-2 py-1.5">
                  <span className="w-5 text-right font-display text-[15px] font-semibold text-white/65">{i + 1}</span>
                  <Artwork src={a.item.artwork} title={a.item.name} size={40} rounded="rounded-full" />
                  <span className="min-w-0 flex-1 truncate text-[13.5px] font-medium">{a.item.name}</span>
                  <div className="h-1.5 w-24 overflow-hidden rounded-full bg-white/[0.06]"><div className="h-full bg-gradient-to-r from-accent to-accent2" style={{ width: `${Math.max(4, (a.minutes / Math.max(0.1, s.topArtists[0].minutes)) * 100)}%` }} /></div>
                  <span className="w-16 text-right text-[12px] tabular-nums text-white/65">{mins(a.minutes)} min</span>
                </div>
              ))}
            </div>
          </div>

          <div className="mb-5 grid gap-5 lg:grid-cols-[1.4fr_1fr]">
            <div className="glass rounded-3xl p-6">
              <h2 className="section-title mb-4">When you listen</h2>
              <div className="flex h-32 items-end gap-1">
                {s.byHour.map((m, h) => (
                  <div key={h} className="group relative flex-1" title={`${hourLabel(h)}: ${mins(m)} min`}>
                    <div className={`w-full rounded-t-md ${h === s.peakHour ? "bg-gradient-to-t from-accent to-accent2" : "bg-white/[0.12]"}`} style={{ height: `${Math.max(2, (m / maxHour) * 128)}px` }} />
                  </div>
                ))}
              </div>
              <div className="mt-1.5 flex justify-between text-[11.5px] text-white/60"><span>12am</span><span>6am</span><span>12pm</span><span>6pm</span><span>11pm</span></div>
            </div>
            <div className="glass rounded-3xl p-6">
              <h2 className="section-title mb-3">Your sound</h2>
              {s.topPacks.length ? s.topPacks.map((pk) => (
                <div key={pk.item} className="flex items-center justify-between py-1.5 text-[13px]"><span className="flex items-center gap-2"><Disc3 className="h-3.5 w-3.5 text-accent2" />{packName(pk.item)}</span><span className="text-white/65">{mins(pk.minutes)} min</span></div>
              )) : <div className="text-[12.5px] text-white/65">No Audio Packs this {p.kind}.</div>}
              <div className="mt-4 text-[12px] font-semibold uppercase tracking-wider text-white/65">Packs to try next</div>
              <div className="mt-2 flex flex-wrap gap-1.5">{recPacks.map((pk) => <button key={pk.id} className="chip" title={pk.desc} onClick={() => applyPack(pk)}>{pk.name}</button>)}</div>
            </div>
          </div>

          {s.recommended.length > 0 && (
            <div className="glass mb-6 rounded-3xl p-6">
              <div className="mb-3 flex items-baseline gap-3"><h2 className="section-title">Recommended songs</h2><span className="text-[12px] text-white/65">Like what you played, but not heard this {p.kind}</span></div>
              <div className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-3">
                {s.recommended.slice(0, 12).map(({ track: t, reason }, i) => (
                  <button key={t.id} className="group min-w-0 text-left" title={reason} onClick={() => play(s.recommended.map((x) => x.track.id), i)}>
                    <Artwork src={t.artwork} title={t.title} size="100%" rounded="rounded-2xl" className="transition-opacity group-hover:opacity-85" />
                    <div className="mt-2 truncate text-[13px] font-medium">{t.title}</div>
                    <div className="truncate text-[11.5px] text-white/65">{t.artist ?? "Unknown artist"}</div>
                  </button>
                ))}
              </div>
            </div>
          )}
          <div className="mb-4 flex items-center gap-2 text-[11.5px] text-white/60"><Flame className="h-3.5 w-3.5" /> Made from your own plays. Nothing leaves this computer.</div>
        </>
      )}
    </div>
  );
}
