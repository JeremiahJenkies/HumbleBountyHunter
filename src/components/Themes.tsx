// Theme gallery in Settings → Appearance: pick, import, paste, export and preview themes.
import { isMac } from "../lib/platform";
import { ClipboardPaste, Copy, Download, Eye, Trash2, Upload } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { BUILTIN_THEMES, parseTheme, THEME_GUIDE, type HbhTheme, type LoaderSpec } from "../lib/theme";
import { activeLoader, toast, useUi } from "../store/ui";
import { Loader } from "./Loader";
import { Modal } from "./ui";

const LOADERS: { id: string; label: string }[] = [
  { id: "theme", label: "From the theme" }, { id: "logo", label: "Expanding logo" }, { id: "code-rain", label: "Green code" },
  { id: "bars", label: "Bars" }, { id: "orbit", label: "Orbit" }, { id: "none", label: "None" },
];

/** Full-screen preview that ends like the real thing. */
function Preview({ spec, onDone }: { spec: LoaderSpec; onDone: () => void }) {
  const [leaving, setLeaving] = useState(false);
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const a = window.setTimeout(() => setLeaving(true), 2600), b = window.setTimeout(() => done.current(), 3100);
    return () => { window.clearTimeout(a); window.clearTimeout(b); };
  }, []);
  // On the body: a blurred panel would trap a fixed element inside itself.
  return createPortal(<div className="fixed inset-0 z-[190] bg-black/70" onClick={onDone}><Loader spec={spec} leaving={leaving} /></div>, document.body);
}

export function ThemeGallery({ children }: { children?: ReactNode }) {
  const { settings: s, setSetting } = useUi();
  const fileIn = useRef<HTMLInputElement>(null);
  const [paste, setPaste] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<LoaderSpec | null>(null);
  const [over, setOver] = useState(false);

  const add = (text: string, name = "") => {
    const t = parseTheme(text, name);
    // Importing a theme again replaces the earlier version of it.
    setSetting("customThemes", [t, ...s.customThemes.filter((x) => x.name !== t.name)].slice(0, 40));
    setSetting("themeName", `my:${t.name}`);
    toast(`“${t.name}” is on. ${isMac ? "⌘⇧⌫" : "Ctrl+Shift+Backspace"} turns any theme off.`, "success", 5000);
  };
  const addFiles = async (files: Iterable<File>) => {
    for (const f of files) try { add(await f.text(), f.name); } catch (e) { toast(`${f.name}: ${(e as Error).message}`, "error", 8000); }
  };
  const copy = (text: string, done: string) => navigator.clipboard.writeText(text).then(() => toast(done, "success", 5000)).catch(() => toast("Couldn't copy", "error"));

  const card = (t: HbhTheme, id: string, own: boolean) => (
    <div key={id} className={`group relative overflow-hidden rounded-2xl border transition ${s.themeName === id ? "border-white/60" : "border-white/[0.08] hover:border-white/25"}`}>
      <button className="block w-full text-left" aria-pressed={s.themeName === id} onClick={() => setSetting("themeName", s.themeName === id ? null : id)}>
        <div className="h-16" style={{ background: `linear-gradient(120deg, ${t.colors?.accent ?? "#8b5cf6"}, ${t.colors?.accent2 ?? "#38bdf8"} 70%), ${t.colors?.background ?? "#0b0c12"}`, boxShadow: `inset 0 -34px 30px -12px ${t.colors?.background ?? "#0b0c12"}` }} />
        <div className="px-3 py-2">
          <div className="truncate text-[13px] font-semibold">{t.name}</div>
          <div className="truncate text-[11.5px] text-white/65">{s.themeName === id ? (s.themeTweaks.length ? "On, with your changes" : "On. Click to turn off") : own ? t.author ?? "Yours" : "Built in"}</div>
        </div>
      </button>
      <div className="absolute right-1.5 top-1.5 flex gap-1 opacity-0 transition focus-within:opacity-100 group-hover:opacity-100">
        {t.loader && t.loader.type !== "none" && <button className="icon-btn h-7 w-7 bg-black/50" aria-label={`Preview ${t.name}'s loading animation`} title="Preview loading animation" onClick={() => setPreview(t.loader!)}><Eye className="h-3.5 w-3.5" /></button>}
        <button className="icon-btn h-7 w-7 bg-black/50" aria-label={`Copy ${t.name}`} title="Copy the theme, to share or edit it" onClick={() => copy(JSON.stringify(t, null, 2), "Theme copied")}><Copy className="h-3.5 w-3.5" /></button>
        {own && <button className="icon-btn h-7 w-7 bg-black/50" aria-label={`Save ${t.name} as a file`} title="Save as a file" onClick={() => {
          const a = document.createElement("a");
          a.href = URL.createObjectURL(new Blob([JSON.stringify(t, null, 2)], { type: "application/json" }));
          a.download = `${t.name.replace(/[^\w -]/g, "").trim() || "theme"}.hbhtheme.json`;
          a.click();
          window.setTimeout(() => URL.revokeObjectURL(a.href), 1000);
        }}><Download className="h-3.5 w-3.5" /></button>}
        {own && <button className="icon-btn h-7 w-7 bg-black/50" aria-label={`Delete ${t.name}`} title="Delete" onClick={() => { setSetting("customThemes", s.customThemes.filter((x) => x !== t)); if (s.themeName === id) setSetting("themeName", null); }}><Trash2 className="h-3.5 w-3.5" /></button>}
      </div>
    </div>
  );

  return (
    <section className={`glass mb-5 rounded-3xl p-6 ${over ? "ring-2 ring-accent" : ""}`}
      onDragOver={(e) => { e.preventDefault(); setOver(true); }} onDragLeave={() => setOver(false)}
      onDrop={(e) => { e.preventDefault(); setOver(false); addFiles(e.dataTransfer.files); }}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="section-title mr-auto">Theme</h2>
        <button className="btn h-8" onClick={() => copy(THEME_GUIDE, "Copied. Paste it to Claude and say what you want your theme to look like.")}><Copy className="h-3.5 w-3.5" /> Instructions for Claude</button>
        <button className="btn h-8" onClick={() => { setPaste(""); setError(null); }}><ClipboardPaste className="h-3.5 w-3.5" /> Paste</button>
        <button className="btn-primary h-8" onClick={() => fileIn.current?.click()}><Upload className="h-3.5 w-3.5" /> Import file</button>
        <input ref={fileIn} type="file" accept=".json,.css" multiple hidden onChange={(e) => { addFiles([...(e.target.files ?? [])]); e.target.value = ""; }} />
      </div>
      <p className="mt-1 text-[12.5px] text-white/65">Colours, CSS and a loading animation in one file. Import a theme file or a plain .css file, or ask Claude to make one: copy the instructions, paste the answer back here.</p>
      <div className="mt-4 grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-3">
        {s.customThemes.map((t) => card(t, `my:${t.name}`, true))}
        {BUILTIN_THEMES.map((t) => card(t, t.name, false))}
      </div>
      <div className="mt-5 flex flex-wrap items-center justify-between gap-3 border-t border-white/[0.06] pt-4">
        <div><div className="text-[13.5px] font-medium">Loading animation</div><div className="mt-0.5 text-[12px] text-white/65">Shown while the app opens.</div></div>
        <div className="flex flex-wrap items-center gap-1.5">
          {LOADERS.map((l) => <button key={l.id} className={`chip ${s.loader === l.id ? "chip-on" : ""}`} onClick={() => setSetting("loader", l.id)}>{l.label}</button>)}
          <button className="icon-btn h-8 w-8" aria-label="Preview loading animation" title="Preview" onClick={() => setPreview(activeLoader(s))}><Eye className="h-4 w-4" /></button>
        </div>
      </div>
      {children && <div className="mt-5 border-t border-white/[0.08] pt-4">{children}</div>}
      <Modal open={paste !== null} onClose={() => setPaste(null)} title="Paste a theme" width={600}>
        <textarea autoFocus className="input h-64 resize-none py-3 font-mono text-[12px]" aria-label="Theme JSON or CSS" placeholder={'{ "hbhTheme": 1, "name": "My theme", … }   or plain CSS'} value={paste ?? ""} onChange={(e) => { setPaste(e.target.value); setError(null); }} spellCheck={false} />
        {error && <p className="mt-2 text-[12.5px] text-rose-300" role="alert">{error}</p>}
        <div className="mt-4 flex justify-end gap-2">
          <button className="btn" onClick={() => setPaste(null)}>Cancel</button>
          <button className="btn-primary" disabled={!paste?.trim()} onClick={() => { try { add(paste!); setPaste(null); } catch (e) { setError((e as Error).message); } }}>Add theme</button>
        </div>
      </Modal>
      {preview && <Preview spec={preview} onDone={() => setPreview(null)} />}
    </section>
  );
}
