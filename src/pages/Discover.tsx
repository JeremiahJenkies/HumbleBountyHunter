// Discover: Jamendo's independent catalogue (its own popularity ordering), your listening-based
// recommendations and recently discovered streams. No invented trends or play counts.
import { Compass, KeyRound, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type DiscoverSection } from "../lib/api";
import { useUi } from "../store/ui";
import { Empty, PageHeader } from "../components/ui";
import { TrackShelf } from "../components/UnifiedTracks";

export function DiscoverPage() {
  const [data, setData] = useState<{ jamendoReady: boolean; sections: DiscoverSection[] } | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const go = useUi((s) => s.go);
  const load = () => {
    setLoading(true);
    setError(null);
    api.discover().then(setData).catch((e) => setError(String(e))).finally(() => setLoading(false));
  };
  useEffect(load, []);

  const filled = data?.sections.filter((s) => s.tracks.length) ?? [];
  const errors = data?.sections.filter((s) => s.error) ?? [];
  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Discover" subtitle="Independent music and picks based on what you actually listen to. Every track shows where it comes from and its licence.">
        <button className="btn" onClick={load} disabled={loading}><RefreshCw className={`h-4 w-4 ${loading ? "animate-spin" : ""}`} /> Refresh</button>
      </PageHeader>

      {data && !data.jamendoReady && (
        <div className="glass relative mb-6 overflow-hidden rounded-3xl p-6">
          <div className="pointer-events-none absolute -right-16 -top-20 h-56 w-56 rounded-full bg-accent2/20 blur-3xl" />
          <div className="relative flex flex-wrap items-center gap-5">
            <div className="grid h-12 w-12 place-items-center rounded-2xl bg-gradient-to-br from-accent to-accent2"><KeyRound className="h-5 w-5" /></div>
            <div className="min-w-[240px] flex-1">
              <div className="font-display text-[17px] font-semibold">Connect Jamendo to fill Discover</div>
              <div className="text-[12.5px] text-white/50">Trending independent music and the genre shelves come from Jamendo's catalogue of 600,000+ Creative Commons tracks. It needs a free API client ID for non-commercial apps.</div>
            </div>
            <button className="btn-primary" onClick={() => go({ name: "settings", section: "sources" })}>Set up in Settings</button>
          </div>
        </div>
      )}

      {error && <div className="mb-4 rounded-2xl bg-rose-500/10 p-4 text-[13px] text-rose-200">{error}</div>}
      {loading && !data && (
        <div className="space-y-8">{[0, 1, 2].map((i) => (
          <div key={i}><div className="mb-3 h-5 w-48 animate-pulse rounded bg-white/[0.06]" />
            <div className="flex gap-3">{Array.from({ length: 6 }).map((_, j) => <div key={j} className="h-[164px] w-[164px] animate-pulse rounded-2xl bg-white/[0.05]" />)}</div></div>
        ))}</div>
      )}

      {filled.map((s) => (
        <section key={s.id} className="mb-8">
          <div className="mb-3 flex items-baseline gap-3">
            <h2 className="section-title">{s.title}</h2>
            <span className="text-[12px] text-white/40">{s.subtitle}</span>
          </div>
          <TrackShelf tracks={s.tracks} />
        </section>
      ))}

      {data && !filled.length && !loading && (
        <Empty icon={<Compass className="h-7 w-7" />} title="Nothing to discover yet"
          body={data.jamendoReady ? "Jamendo returned no tracks right now. Try Refresh in a moment." : "Connect Jamendo, or play some music so HumbleBountyHunter can learn what you like."} />
      )}
      {errors.length > 0 && (
        <div className="mt-2 text-[11.5px] text-white/35">Some shelves couldn't load: {Array.from(new Set(errors.map((e) => e.error))).join(" · ")}</div>
      )}
      {data?.jamendoReady && (
        <div className="mt-6 text-[11px] text-white/30">Catalogue and popularity order from Jamendo (jamendo.com). Music by its creators under Creative Commons licences; open any track to visit its page.</div>
      )}
    </div>
  );
}
