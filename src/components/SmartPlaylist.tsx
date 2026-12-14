// Smart playlist builder: rules that keep a playlist up to date by themselves.
import { Plus, Trash2, Wand2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Genre } from "../lib/api";
import { BUILTIN_PACKS } from "../lib/packs";
import { toast, useUi } from "../store/ui";
import { Modal } from "./ui";

export interface Condition { field: string; op: string; value?: string | number | boolean }
export interface Rules { matchAll: boolean; conditions: Condition[]; sort?: string; limit?: number | null }

const FIELDS: { id: string; label: string; ops: [string, string][]; kind: "text" | "number" | "days" | "bool" | "genre" | "source" | "pack" | "none" }[] = [
  { id: "genre", label: "Genre", ops: [["is", "is"], ["isNot", "is not"], ["contains", "contains"]], kind: "genre" },
  { id: "artist", label: "Artist", ops: [["is", "is"], ["isNot", "is not"], ["contains", "contains"]], kind: "text" },
  { id: "title", label: "Title", ops: [["contains", "contains"], ["is", "is"]], kind: "text" },
  { id: "album", label: "Album", ops: [["contains", "contains"], ["is", "is"]], kind: "text" },
  { id: "source", label: "Source", ops: [["is", "is"], ["isNot", "is not"]], kind: "source" },
  { id: "favourite", label: "Favourite", ops: [["is", "is"]], kind: "bool" },
  { id: "plays", label: "Play count", ops: [["gt", "more than"], ["lt", "less than"], ["is", "exactly"]], kind: "number" },
  { id: "lastPlayed", label: "Last played", ops: [["within", "in the last"], ["notWithin", "not in the last"], ["never", "never"]], kind: "days" },
  { id: "added", label: "Added", ops: [["within", "in the last"], ["notWithin", "more than"]], kind: "days" },
  { id: "duration", label: "Length (seconds)", ops: [["lt", "shorter than"], ["gt", "longer than"]], kind: "number" },
  { id: "year", label: "Year", ops: [["is", "is"], ["gt", "after"], ["lt", "before"]], kind: "number" },
  { id: "pack", label: "Played with Audio Pack", ops: [["is", "is"]], kind: "pack" },
];

export const TEMPLATES: { name: string; rules: Rules }[] = [
  { name: "Phonk I haven't played this month", rules: { matchAll: true, conditions: [{ field: "genre", op: "contains", value: "phonk" }, { field: "lastPlayed", op: "notWithin", value: 30 }], sort: "least" } },
  { name: "Never played", rules: { matchAll: true, conditions: [{ field: "lastPlayed", op: "never" }], sort: "added" } },
  { name: "Most played", rules: { matchAll: true, conditions: [{ field: "plays", op: "gt", value: 3 }], sort: "plays", limit: 50 } },
  { name: "Added this week", rules: { matchAll: true, conditions: [{ field: "added", op: "within", value: 7 }], sort: "added" } },
  { name: "Forgotten favourites", rules: { matchAll: true, conditions: [{ field: "favourite", op: "is", value: true }, { field: "lastPlayed", op: "notWithin", value: 60 }], sort: "random" } },
  { name: "My slowed + reverb songs", rules: { matchAll: true, conditions: [{ field: "pack", op: "is", value: "slowed-reverb" }], sort: "plays" } },
  { name: "Short songs (under 2:30)", rules: { matchAll: true, conditions: [{ field: "duration", op: "lt", value: 150 }], sort: "random" } },
];

const blank = (): Condition => ({ field: "genre", op: "is", value: "" });

export function SmartPlaylistDialog({ open, id, initial, onClose }: { open: boolean; id?: number; initial?: { name: string; rules: Rules } | null; onClose: () => void }) {
  const [name, setName] = useState("");
  const [rules, setRules] = useState<Rules>({ matchAll: true, conditions: [blank()], sort: "recent", limit: null });
  const [count, setCount] = useState<number | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [genres, setGenres] = useState<Genre[]>([]);
  useEffect(() => {
    if (!open) return;
    setName(initial?.name ?? "");
    setRules(initial?.rules ?? { matchAll: true, conditions: [blank()], sort: "recent", limit: null });
    api.genres().then(setGenres).catch(() => {});
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const t = window.setTimeout(() => {
      api.smartPreview(rules).then((r) => { setCount(r.length); setErr(null); }).catch((e) => { setCount(null); setErr(String(e)); });
    }, 250);
    return () => window.clearTimeout(t);
  }, [JSON.stringify(rules), open]);

  const setCond = (i: number, c: Partial<Condition>) => setRules((r) => ({ ...r, conditions: r.conditions.map((x, j) => (j === i ? { ...x, ...c } : x)) }));
  const save = async () => {
    try {
      const pid = await api.setPlaylistRules(id ?? null, name.trim() || "Smart playlist", rules);
      if (id && name.trim()) await api.updatePlaylist(id, { name: name.trim() });
      useUi.getState().bumpLibrary();
      toast(id ? "Smart playlist updated" : `Created “${name.trim() || "Smart playlist"}”`, "success");
      onClose();
      useUi.getState().go({ name: "playlist", id: pid });
    } catch (e) {
      toast(String(e), "error");
    }
  };

  return (
    <Modal open={open} onClose={onClose} title={id ? "Edit smart playlist" : "New smart playlist"} width={640}>
      <div className="space-y-4">
        {!id && (
          <div>
            <div className="label mb-1.5">Start from</div>
            <div className="flex flex-wrap gap-1.5">{TEMPLATES.map((t) => <button key={t.name} className="chip h-7 text-[12px]" onClick={() => { setName(t.name); setRules(t.rules); }}><Wand2 className="h-3 w-3" /> {t.name}</button>)}</div>
          </div>
        )}
        <input className="input" placeholder="Playlist name" value={name} onChange={(e) => setName(e.target.value)} aria-label="Smart playlist name" />
        <div className="flex items-center gap-2 text-[13px]">
          Songs that match
          <select className="input h-8 w-auto" value={rules.matchAll ? "all" : "any"} onChange={(e) => setRules({ ...rules, matchAll: e.target.value === "all" })} aria-label="Match all or any">
            <option value="all">all</option><option value="any">any</option>
          </select>
          of these rules:
        </div>
        <div className="space-y-2">
          {rules.conditions.map((c, i) => {
            const f = FIELDS.find((x) => x.id === c.field) ?? FIELDS[0];
            return (
              <div key={i} className="flex items-center gap-2">
                <select className="input h-9 w-[190px]" value={c.field} aria-label="Rule field" onChange={(e) => { const nf = FIELDS.find((x) => x.id === e.target.value)!; setCond(i, { field: nf.id, op: nf.ops[0][0], value: nf.kind === "bool" ? true : nf.kind === "days" ? 30 : nf.kind === "number" ? 0 : "" }); }}>
                  {FIELDS.map((x) => <option key={x.id} value={x.id}>{x.label}</option>)}
                </select>
                <select className="input h-9 w-[150px]" value={c.op} aria-label="Rule operator" onChange={(e) => setCond(i, { op: e.target.value })}>
                  {f.ops.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                </select>
                {c.op !== "never" && (
                  f.kind === "genre" && c.op !== "contains" ? (
                    <select className="input h-9 flex-1" value={String(c.value ?? "")} aria-label="Genre" onChange={(e) => setCond(i, { value: e.target.value })}>
                      <option value="">Choose a genre…</option>{genres.map((g) => <option key={g.genre} value={g.genre}>{g.genre}</option>)}
                    </select>
                  ) : f.kind === "source" ? (
                    <select className="input h-9 flex-1" value={String(c.value ?? "local")} aria-label="Source" onChange={(e) => setCond(i, { value: e.target.value })}>
                      <option value="local">Local files</option><option value="jamendo">Jamendo</option><option value="soundcloud">SoundCloud</option>
                    </select>
                  ) : f.kind === "bool" ? (
                    <select className="input h-9 flex-1" value={c.value ? "yes" : "no"} aria-label="Favourite" onChange={(e) => setCond(i, { value: e.target.value === "yes" })}>
                      <option value="yes">yes</option><option value="no">no</option>
                    </select>
                  ) : f.kind === "pack" ? (
                    <select className="input h-9 flex-1" value={String(c.value ?? "")} aria-label="Audio Pack" onChange={(e) => setCond(i, { value: e.target.value })}>
                      <option value="">Choose a pack…</option>{BUILTIN_PACKS.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                    </select>
                  ) : (
                    <div className="flex flex-1 items-center gap-2">
                      <input className="input h-9" type={f.kind === "text" || f.kind === "genre" ? "text" : "number"} min={0} value={String(c.value ?? "")} aria-label="Rule value"
                        onChange={(e) => setCond(i, { value: f.kind === "text" || f.kind === "genre" ? e.target.value : Number(e.target.value) })} />
                      {f.kind === "days" && <span className="text-[12.5px] text-white/50">days</span>}
                    </div>
                  )
                )}
                <button className="icon-btn h-9 w-9 shrink-0" aria-label="Remove rule" disabled={rules.conditions.length === 1} onClick={() => setRules({ ...rules, conditions: rules.conditions.filter((_, j) => j !== i) })}><Trash2 className="h-4 w-4" /></button>
              </div>
            );
          })}
          <button className="chip" onClick={() => setRules({ ...rules, conditions: [...rules.conditions, blank()] })}><Plus className="h-3.5 w-3.5" /> Add rule</button>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-[13px]">
          Order by
          <select className="input h-8 w-auto" value={rules.sort ?? "recent"} onChange={(e) => setRules({ ...rules, sort: e.target.value })} aria-label="Order">
            <option value="recent">Recently played</option><option value="plays">Most played</option><option value="least">Least played</option>
            <option value="added">Recently added</option><option value="title">Title</option><option value="random">Shuffle</option><option value="duration">Longest</option>
          </select>
          and limit to
          <input className="input h-8 w-[80px]" type="number" min={1} placeholder="no limit" value={rules.limit ?? ""} onChange={(e) => setRules({ ...rules, limit: e.target.value ? Number(e.target.value) : null })} aria-label="Limit" />
          songs
        </div>
        <div className="flex items-center justify-between border-t border-white/[0.06] pt-3">
          <span className={`text-[12.5px] ${err ? "text-amber-300" : "text-white/50"}`}>{err ? "Finish the rules to see matches" : count == null ? "…" : `${count} song${count === 1 ? "" : "s"} match right now — the list updates itself`}</span>
          <div className="flex gap-2"><button className="btn" onClick={onClose}>Cancel</button><button className="btn-primary" disabled={!!err} onClick={save}>{id ? "Save" : "Create"}</button></div>
        </div>
      </div>
    </Modal>
  );
}
