// Custom themes: one JSON file (.hbhtheme.json) with colours, CSS and a loading animation, or a
// plain .css file. Themes are data: they can restyle the app but never run code or load anything
// from the internet.

export const LOADER_TYPES = ["logo", "code-rain", "bars", "orbit", "custom", "none"] as const;
export type LoaderType = (typeof LOADER_TYPES)[number];

export interface LoaderLayer { text?: string; image?: string; class?: string; count?: number }
export interface LoaderSpec {
  type: LoaderType;
  /** See-through window while loading: only the animation floats on the desktop. */
  transparent?: boolean;
  color?: string;
  color2?: string;
  /** Line under the animation. */
  text?: string;
  /** Characters used by code-rain. */
  characters?: string;
  /** 0.25 (slow) to 4 (fast). */
  speed?: number;
  /** Shortest time on screen in milliseconds (0 to 6000). */
  minMs?: number;
  /** Own picture instead of the app logo ("logo" type): a data:image/… URL. */
  image?: string;
  /** "custom" type: elements stacked in the centre, animated by `css`. */
  layers?: LoaderLayer[];
  css?: string;
}

export interface HbhTheme {
  hbhTheme: 1;
  name: string;
  author?: string;
  colors?: { background?: string; accent?: string; accent2?: string };
  glass?: { blur?: number; opacity?: number };
  corners?: "round" | "soft" | "sharp";
  /** Extra CSS for the whole app. */
  css?: string;
  loader?: LoaderSpec;
}

const MAX_BYTES = 1_500_000;
const HEX = /^#[0-9a-f]{6}$/i;
const DATA_IMAGE = /^data:image\/(png|jpeg|webp|gif|svg\+xml)[;,]/i;

class ThemeError extends Error {}
const fail = (m: string): never => { throw new ThemeError(m); };

/** Refuse CSS that could reach the internet. Escapes are refused too, as they can hide a url(). */
export function checkCss(css: string, where = "css"): string {
  const c = css.replace(/\/\*[\s\S]*?(\*\/|$)/g, " ");
  if (/@import/i.test(c)) fail(`${where}: @import isn't allowed. Put all the CSS in the theme.`);
  if (/\\[0-9a-f]{1,6}/i.test(c.replace(/(["'])(?:(?!\1)[^\\]|\\.)*\1/g, (s) => (/url|http|import/i.test(s) ? s : "")))) fail(`${where}: escaped characters are only allowed inside text such as content: "…".`);
  for (const m of c.matchAll(/url\(\s*(["']?)([^)]*?)\1\s*\)/gi)) {
    if (!DATA_IMAGE.test(m[2].trim()) && !m[2].trim().startsWith("#")) fail(`${where}: url() may only hold a data:image/… picture, not a web address.`);
  }
  if (/image-set\(|-webkit-image-set\(|src\(/i.test(c) || /(https?:)?\/\/[a-z0-9]/i.test(c.replace(/url\([^)]*\)/gi, ""))) fail(`${where}: web addresses aren't allowed.`);
  let depth = 0;
  for (const ch of c.replace(/(["'])(?:(?!\1)[^\\]|\\.)*\1/g, "")) {
    if (ch === "{") depth++;
    if (ch === "}" && --depth < 0) break;
  }
  if (depth !== 0) fail(`${where}: the { and } don't match up.`);
  return css;
}

const str = (v: unknown, max: number) => (typeof v === "string" && v.trim() ? v.slice(0, max) : undefined);
const num = (v: unknown, lo: number, hi: number) => (typeof v === "number" && isFinite(v) ? Math.min(hi, Math.max(lo, v)) : undefined);
function colour(v: unknown, where: string): string | undefined {
  if (v == null) return undefined;
  return typeof v === "string" && HEX.test(v) ? v : fail(`${where} must be a colour like #8b5cf6.`);
}
function picture(v: unknown, where: string): string | undefined {
  if (v == null) return undefined;
  return typeof v === "string" && DATA_IMAGE.test(v) ? v : fail(`${where} must be a data:image/… picture.`);
}

function parseLoader(v: unknown): LoaderSpec | undefined {
  if (v == null) return undefined;
  const o = v as Record<string, unknown>;
  if (typeof v !== "object" || !LOADER_TYPES.includes(o.type as LoaderType)) fail(`loader.type must be one of: ${LOADER_TYPES.join(", ")}.`);
  const layers = o.layers == null ? undefined : Array.isArray(o.layers) ? o.layers.slice(0, 24).map((l, i) => {
    const x = (l ?? {}) as Record<string, unknown>;
    return { text: str(x.text, 400), image: picture(x.image, `loader.layers[${i}].image`), class: str(x.class, 80)?.replace(/[^\w -]/g, ""), count: num(x.count, 1, 60) };
  }) : fail("loader.layers must be a list.");
  if (o.type === "custom" && !layers?.length) fail("A custom loader needs at least one entry in loader.layers.");
  return {
    type: o.type as LoaderType,
    transparent: o.transparent === true,
    color: colour(o.color, "loader.color"),
    color2: colour(o.color2, "loader.color2"),
    text: str(o.text, 80),
    characters: str(o.characters, 200),
    speed: num(o.speed, 0.25, 4),
    minMs: num(o.minMs, 0, 6000),
    image: picture(o.image, "loader.image"),
    layers,
    css: typeof o.css === "string" ? checkCss(o.css, "loader.css") : undefined,
  };
}

/** Read a theme from file contents: theme JSON (also inside a Markdown code block) or plain CSS. */
export function parseTheme(input: string, fileName = ""): HbhTheme {
  if (input.length > MAX_BYTES) fail("That theme is over 1.5 MB. Use smaller pictures.");
  const fence = input.match(/```(?:json|css)?\s*\n([\s\S]*?)```/);
  const text = (fence ? fence[1] : input).trim().replace(/^\uFEFF/, "");
  if (!text) fail("That file is empty.");
  const base = fileName.replace(/^.*[\\/]/, "").replace(/(\.hbhtheme)?\.(json|css)$/i, "");
  if (!text.startsWith("{")) {
    if (!/[{][^}]*[}]/.test(text)) fail("This is neither a theme file nor CSS.");
    return { hbhTheme: 1, name: base || "My CSS theme", css: checkCss(text) };
  }
  let o: Record<string, unknown> = {};
  try { o = JSON.parse(text); } catch (e) { fail(`The theme isn't valid JSON: ${(e as Error).message}`); }
  if (o.hbhTheme !== 1) fail('This isn\'t a HumbleBountyHunter theme ("hbhTheme": 1 is missing).');
  const c = (o.colors ?? {}) as Record<string, unknown>;
  const g = (o.glass ?? {}) as Record<string, unknown>;
  return {
    hbhTheme: 1,
    name: str(o.name, 60) ?? (base || "Untitled theme"),
    author: str(o.author, 60),
    colors: { background: colour(c.background, "colors.background"), accent: colour(c.accent, "colors.accent"), accent2: colour(c.accent2, "colors.accent2") },
    glass: { blur: num(g.blur, 0, 40), opacity: num(g.opacity, 0.3, 2) },
    corners: ["round", "soft", "sharp"].includes(o.corners as string) ? (o.corners as HbhTheme["corners"]) : undefined,
    css: typeof o.css === "string" ? checkCss(o.css) : undefined,
    loader: parseLoader(o.loader),
  };
}

export function triplet(hex: string): string {
  const n = parseInt(hex.slice(1), 16);
  return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
}

/** Put a theme (or none) on the page. Runs after the normal appearance settings. */
export function applyTheme(t: HbhTheme | null, lite: boolean, tweaked: ReadonlySet<string> = new Set()) {
  const r = document.documentElement;
  const set = (k: string, v: string | null | undefined) => (v ? r.style.setProperty(k, v) : undefined);
  const own = (...keys: string[]) => keys.some((k) => tweaked.has(k));
  if (t?.colors?.background && !own("theme")) set("--bg", t.colors.background); else r.style.removeProperty("--bg");
  if (t) {
    if (!own("accent", "customAccent")) set("--accent", t.colors?.accent && triplet(t.colors.accent));
    if (!own("accent", "customAccent2")) set("--accent2", t.colors?.accent2 && triplet(t.colors.accent2));
    if (t.glass?.blur != null && !lite && !own("glassBlur")) set("--glass-blur", `${t.glass.blur}px`);
    if (t.glass?.opacity != null && !own("panelOpacity")) set("--panel-alpha", String(t.glass.opacity));
    if (t.corners && !own("corners")) r.dataset.corners = t.corners;
  }
  setSheet("theme", t?.css);
}

const sheets: Record<string, CSSStyleSheet> = {};
/** Theme CSS as a constructed style sheet: the app's security policy blocks injected <style> tags. */
export function setSheet(key: string, css: string | undefined) {
  const old = sheets[key];
  if (!css) {
    if (old) { document.adoptedStyleSheets = document.adoptedStyleSheets.filter((x) => x !== old); delete sheets[key]; }
    return;
  }
  const s = old ?? new CSSStyleSheet();
  s.replaceSync(css);
  if (!old) { sheets[key] = s; document.adoptedStyleSheets = [...document.adoptedStyleSheets, s]; }
}

// ---------------------------------------------------------------- loader choice

/** The loader is needed before the settings are read, so the last one is remembered here. */
const LOADER_KEY = "hbh.loader";
export const DEFAULT_LOADER: LoaderSpec = { type: "logo", transparent: true, minMs: 1100 };

export function savedLoader(): LoaderSpec {
  try { return parseLoader(JSON.parse(localStorage.getItem(LOADER_KEY) ?? "null")) ?? DEFAULT_LOADER; } catch { return DEFAULT_LOADER; }
}
export function rememberLoader(l: LoaderSpec) {
  try { localStorage.setItem(LOADER_KEY, JSON.stringify(l)); } catch { /* default next time */ }
}

// ---------------------------------------------------------------- built-in themes

export const BUILTIN_THEMES: HbhTheme[] = [
  {
    hbhTheme: 1, name: "Terminal", author: "HumbleBountyHunter",
    colors: { background: "#020a05", accent: "#16a34a", accent2: "#4ade80" }, glass: { blur: 10, opacity: 0.8 }, corners: "sharp",
    css: `.app-bg { background: repeating-linear-gradient(0deg, rgba(74,222,128,.025) 0 1px, transparent 1px 3px), radial-gradient(900px 600px at 50% 0%, rgba(22,163,74,.16), transparent 70%), var(--bg) !important; }\n.section-title, .font-display { font-family: ui-monospace, Consolas, monospace !important; letter-spacing: 0; }`,
    loader: { type: "code-rain", color: "#22c55e", text: "DECRYPTING LIBRARY", minMs: 1800 },
  },
  {
    hbhTheme: 1, name: "Bounty Sunset", author: "HumbleBountyHunter",
    colors: { background: "#12061f", accent: "#ff4d7a", accent2: "#ffb347" }, glass: { blur: 26, opacity: 1 },
    css: `.app-bg { background: radial-gradient(900px 500px at 50% 115%, rgba(255,148,66,.3), transparent 65%), radial-gradient(1000px 700px at 50% 130%, rgba(235,42,158,.35), transparent 70%), var(--bg) !important; }`,
    loader: { type: "logo", transparent: true, color: "#ff9442", color2: "#eb2a9e", minMs: 1300 },
  },
  {
    hbhTheme: 1, name: "Deep Space", author: "HumbleBountyHunter",
    colors: { background: "#05060f", accent: "#6366f1", accent2: "#67e8f9" }, glass: { blur: 30, opacity: 0.75 },
    css: `.app-bg { background: radial-gradient(1px 1px at 20% 30%, #fff8, transparent), radial-gradient(1px 1px at 70% 15%, #fff6, transparent), radial-gradient(1.5px 1.5px at 45% 75%, #fff7, transparent), radial-gradient(1px 1px at 85% 60%, #fff8, transparent), radial-gradient(1000px 700px at 80% -10%, rgba(99,102,241,.22), transparent 65%), var(--bg) !important; }`,
    loader: { type: "orbit", color: "#818cf8", color2: "#67e8f9", minMs: 1300 },
  },
  {
    hbhTheme: 1, name: "Studio Mono", author: "HumbleBountyHunter",
    colors: { background: "#0d0d0f", accent: "#a1a1aa", accent2: "#fafafa" }, glass: { blur: 0, opacity: 1.3 }, corners: "soft",
    loader: { type: "bars", color: "#fafafa", color2: "#71717a", minMs: 900 },
  },
];

// ---------------------------------------------------------------- instructions for an AI

/** Everything an AI needs to make a theme that imports first time (also docs/THEMES.md). */
export const THEME_GUIDE = `Make a theme for my music player HumbleBountyHunter. Reply with ONE JSON code block and nothing else, so I can copy it into Settings → Appearance → Themes → Paste.

What I want: <describe the look and the loading animation here>

FORMAT
{
  "hbhTheme": 1,
  "name": "Theme name",
  "author": "optional",
  "colors": { "background": "#0b0c12", "accent": "#8b5cf6", "accent2": "#38bdf8" },
  "glass": { "blur": 24, "opacity": 1 },
  "corners": "round",
  "css": "extra CSS for the whole app",
  "loader": { ... }
}
Only hbhTheme and name are required. Colours are #rrggbb. glass.blur is 0-40, glass.opacity 0.3-2, corners is round, soft or sharp.

LOADER (shown while the app starts)
- type: "logo" (logo in the middle that expands out), "code-rain" (glyphs falling in columns), "bars" (equaliser bars), "orbit" (dots circling), "custom", or "none".
- All types: transparent (true = the window is see-through and only the animation floats on the desktop), color, color2, text (short line underneath), speed (0.25-4), minMs (0-6000, shortest time shown).
- logo: image (optional data:image/... picture instead of the app logo).
- code-rain: characters (optional string of glyphs to use).
- custom: layers, a list of { "text": "...", "image": "data:image/...", "class": "my-class", "count": 1 } stacked in the centre, plus css that styles and animates them. count repeats a layer; each copy gets the CSS variable --i (0, 1, 2...) for delays and rotation. Everything sits inside .hbh-loader. When loading ends, .hbh-loader gets the class .leaving for 500 ms: use it for an exit animation.

CSS YOU CAN USE
- Variables on :root: --bg (colour), --accent and --accent2 (space-separated RGB, use as rgb(var(--accent) / 0.5)), --glass-blur, --panel-alpha.
- Classes: .app-bg (window background; add !important to replace it), .app-sheet (sidebar, page and player bar), .glass (panels on the page), .glass-strong (menus, dialogs), .btn, .btn-primary, .icon-btn, .chip, .chip-on, .input, .section-title, .font-display (headings), .grad-text, .label, nav[aria-label="Main"] (sidebar), footer (player bar), input.slider (sliders).

RULES
- No @import, no web addresses, no remote fonts or pictures. Pictures must be data:image/... URLs; prefer CSS gradients or small inline SVG.
- Don't hide controls or change layout sizes. Keep text readable: the interface uses white text on dark panels.
- Animate only transform and opacity, so it stays light.
- Escape quotes and newlines correctly so the JSON is valid.`;
