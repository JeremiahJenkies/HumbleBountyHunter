// Universal search over every connected provider, with provider and genre filters, artist/album
// tabs, paging, per-provider errors and duplicate merging (done in Rust).
import { openUrl } from "@tauri-apps/plugin-opener";
import { AlertTriangle, ExternalLink, Loader2, Search as SearchIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type ProviderInfo, type SearchResult, type SearchSort, type UnifiedTrack } from "../lib/api";
import { useUi } from "../store/ui";
import { Artwork, Empty, PageHeader } from "../components/ui";
import { UnifiedRows } from "../components/UnifiedTracks";

const GENRES = ["Electronic", "Hip-Hop", "Phonk", "Pop", "Rock", "Ambient", "Classical", "Jazz", "Lo-fi", "Metal", "Soundtrack"];
const tagOf = (g: string) => g.toLowerCase().replace(/[^a-z0-9]/g, "");

export function SearchPage({ initial }: { initial?: string }) {
  const search = useUi((s) => s.search);
  const go = useUi((s) => s.go);
  const q = (search || initial || "").trim();
  const [kind, setKind] = useState<"tracks" | "artists" | "albums">("tracks");
  const [genre, setGenre] = useState<string | null>(null);
  const [sort, setSort] = useState<SearchSort>("relevance");
  const [providers, setProviders] = useState<ProviderInfo[]>([]);
  const [enabled, setEnabled] = useState<string[] | null>(null);
  const [res, setRes] = useState<SearchResult | null>(null);
  const [page, setPage] = useState(0);
  const [loading, setLoading] = useState(false);
  const seq = useRef(0);

  useEffect(() => { api.providers().then(setProviders).catch(() => {}); }, []);
  const searchable = providers.filter((p) => p.canSearch);
  const active = enabled ?? searchable.filter((p) => p.connected).map((p) => p.id);

  // Debounced search; stale replies are ignored.
  useEffect(() => {
    if (!q && !genre) { setRes(null); return; }
    const my = ++seq.current;
    setLoading(true);
    const id = window.setTimeout(() => {
      api.searchAll(q, { kind, providers: active, genre: genre ? tagOf(genre) : null, sort, page: 0 })
        .then((r) => { if (my === seq.current) { setRes(r); setPage(0); } })
        .catch((e) => { if (my === seq.current) setRes({ tracks: [], artists: [], albums: [], errors: { search: String(e) }, more: [] }); })
        .finally(() => { if (my === seq.current) setLoading(false); });
    }, 280);
    return () => window.clearTimeout(id);
  }, [q, kind, genre, sort, active.join(",")]);

  const loadMore = async () => {
    if (!res) return;
    setLoading(true);
    try {
      const r = await api.searchAll(q, { kind, providers: res.more, genre: genre ? tagOf(genre) : null, sort, page: page + 1 });
      const seen = new Set(res.tracks.map((t) => t.id));
      setRes({ ...r, tracks: [...res.tracks, ...r.tracks.filter((t: UnifiedTrack) => !seen.has(t.id))], artists: [...res.artists, ...r.artists], albums: [...res.albums, ...r.albums] });
      setPage(page + 1);
    } finally {
      setLoading(false);
    }
  };

  const toggleProvider = (id: string) => setEnabled(active.includes(id) ? active.filter((x) => x !== id) : [...active, id]);
  const entities = kind === "artists" ? res?.artists ?? [] : kind === "albums" ? res?.albums ?? [] : [];

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title={q ? `Results for “${q}”` : "Search"} subtitle={searchable.filter((p) => p.connected).length > 1 ? "Across every source you have connected. A song found in several places is shown once." : undefined} />
      <div className="mb-4 flex flex-wrap items-center gap-2">
        {(["tracks", "artists", "albums"] as const).map((k) => <button key={k} className={`chip capitalize ${kind === k ? "chip-on" : ""}`} onClick={() => setKind(k)}>{k}</button>)}
        {searchable.filter((p) => p.connected).length > 1 && <div className="mx-2 h-5 w-px bg-white/10" />}
        {searchable.filter((p) => p.connected).length > 1 && searchable.filter((p) => p.connected).map((p) => (
          <button key={p.id} className={`chip ${active.includes(p.id) ? "chip-on" : ""} ${p.connected ? "" : "opacity-45"}`} disabled={!p.connected}
            title={p.connected ? `Search ${p.name}` : `${p.name} needs ${p.needs}`} onClick={() => toggleProvider(p.id)}>{p.name}</button>
        ))}
        {active.includes("jamendo") && (
          <select className="input h-8 w-auto rounded-full text-[12.5px]" value={sort} onChange={(e) => setSort(e.target.value as SearchSort)} aria-label="Sort Jamendo results" title="Order of Jamendo results. Your own library is always listed first.">
            <option value="relevance">Jamendo: best match</option>
            <option value="popular">Jamendo: most popular</option>
            <option value="newest">Jamendo: newest</option>
          </select>
        )}
        {loading && <Loader2 className="ml-2 h-4 w-4 animate-spin text-white/65" />}
      </div>
      <div className="mb-6 flex flex-wrap gap-1.5">
        {GENRES.map((g) => <button key={g} className={`chip h-7 text-[12px] ${genre === g ? "chip-on" : ""}`} onClick={() => setGenre(genre === g ? null : g)}>{g}</button>)}
      </div>

      {res && Object.entries(res.errors).map(([p, e]) => (
        <div key={p} className="mb-3 flex items-center gap-2 rounded-xl bg-amber-400/10 px-3 py-2 text-[12.5px] text-amber-200"><AlertTriangle className="h-4 w-4 shrink-0" /> {providers.find((x) => x.id === p)?.name ?? p}: {e}</div>
      ))}

      {!q && !genre && (
        <Empty icon={<SearchIcon className="h-7 w-7" />} title="Type in the search bar and press Enter" body="Or pick a genre above to browse it across your connected sources." />
      )}
      {res && kind === "tracks" && (res.tracks.length ? <UnifiedRows tracks={res.tracks} /> : !loading && <Empty icon={<SearchIcon className="h-7 w-7" />} title="No tracks found" body="Try another spelling, or turn on more sources." />)}
      {res && kind !== "tracks" && (
        entities.length ? (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-4">
            {entities.map((e) => (
              <button key={e.id} className="group text-left" onClick={() => e.url && openUrl(e.url)} title={e.url ? `Open on Jamendo` : undefined}>
                <Artwork src={e.image} title={e.name} size="100%" rounded={kind === "artists" ? "rounded-full" : "rounded-2xl"} className="aspect-square" />
                <div className="mt-2 truncate text-[13px] font-semibold">{e.name}</div>
                <div className="flex items-center gap-1 truncate text-[11.5px] text-white/65">{e.artist ?? "Jamendo"} {e.url && <ExternalLink className="h-3 w-3" />}</div>
              </button>
            ))}
          </div>
        ) : !loading && <Empty icon={<SearchIcon className="h-7 w-7" />} title={`No ${kind} found`} body={active.includes("jamendo") ? "Artist and album search uses Jamendo." : "Artist and album search needs Jamendo — set it up in Settings → Sources."} />
      )}
      {res && res.more.length > 0 && (
        <div className="my-6 flex justify-center"><button className="btn" onClick={loadMore} disabled={loading}>Load more</button></div>
      )}
      {res?.tracks.some((t) => t.providerId === "jamendo") && <div className="mt-4 text-[11.5px] text-white/60">Jamendo results: music by its creators, provided by Jamendo (jamendo.com), under each track's Creative Commons licence.</div>}
      {q && <button className="mt-6 text-[12px] text-white/65 hover:text-white/70" onClick={() => go({ name: "library", tab: "tracks" })}>Only search my library instead →</button>}
    </div>
  );
}
