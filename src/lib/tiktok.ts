// TikTok favourites import, from TikTok's own "Download your data" export (JSON).
//
// The export holds links and dates only, never audio. HumbleBountyHunter never downloads anything from
// TikTok: it reads the sound names from the favourite-sound links and looks for the same song in
// your library and on Jamendo. Liked *videos* carry no sound information, so they are counted
// but can't be matched without scraping TikTok, which HumbleBountyHunter doesn't do.

export interface TikTokSound {
  /** TikTok's numeric sound id, from the link. */
  id: string;
  /** Sound name read from the link ("original sound" when the creator didn't name it). */
  name: string;
  link: string;
  date: string | null;
  /** The sound is a creator's untitled recording; it can't be matched to a song. */
  original: boolean;
}

export interface TikTokImport {
  sounds: TikTokSound[];
  likedVideos: number;
  favouriteVideos: number;
}

type J = unknown;

const isObj = (v: J): v is Record<string, J> => typeof v === "object" && v !== null && !Array.isArray(v);
const norm = (k: string) => k.toLowerCase().replace(/[^a-z]/g, "");

/** Find every array stored under a key whose normalised name matches one of `keys`, anywhere. */
function findLists(root: J, keys: string[]): J[][] {
  const out: J[][] = [];
  const walk = (v: J, depth: number) => {
    if (depth > 8) return;
    if (Array.isArray(v)) { v.forEach((x) => walk(x, depth + 1)); return; }
    if (!isObj(v)) return;
    for (const [k, x] of Object.entries(v)) {
      if (keys.includes(norm(k)) && Array.isArray(x)) out.push(x);
      else walk(x, depth + 1);
    }
  };
  walk(root, 0);
  return out;
}

function field(o: J, names: string[]): string | null {
  if (!isObj(o)) return null;
  for (const [k, v] of Object.entries(o)) if (names.includes(norm(k)) && typeof v === "string" && v.trim()) return v.trim();
  return null;
}

/** Name and id from a sound link such as https://www.tiktok.com/music/Snowfall-Slowed-7123456789012345678 */
export function parseSoundLink(link: string): { id: string; name: string } | null {
  const m = link.match(/\/music\/([^/?#]*?)-?(\d{6,})(?:[/?#]|$)/);
  if (!m) return null;
  let slug = m[1] ?? "";
  try { slug = decodeURIComponent(slug); } catch { /* keep raw */ }
  const name = slug.replace(/[-_]+/g, " ").replace(/\s+/g, " ").trim();
  return { id: m[2], name: name || "original sound" };
}

export function parseTikTokExport(data: J): TikTokImport {
  const soundLists = findLists(data, ["favoritesoundlist", "favouritesoundlist", "favoritesounds"]);
  const seen = new Set<string>();
  const sounds: TikTokSound[] = [];
  for (const list of soundLists) {
    for (const item of list) {
      const link = field(item, ["link", "soundlink", "url"]);
      if (!link) continue;
      const p = parseSoundLink(link);
      if (!p || seen.has(p.id)) continue;
      seen.add(p.id);
      const original = /^(original sound|sonido original|son original|som original|suono originale|originalton)\b/i.test(p.name) || /^original sound /i.test(p.name);
      sounds.push({ id: p.id, name: p.name, link, date: field(item, ["date"]), original });
    }
  }
  const count = (keys: string[]) => findLists(data, keys).reduce((n, l) => n + l.length, 0);
  return {
    sounds,
    likedVideos: count(["itemfavoritelist", "itemfavouritelist"]),
    favouriteVideos: count(["favoritevideolist", "favouritevideolist"]),
  };
}

/** Text used to search for a sound: drops TikTok decorations like "slowed", "sped up", "(remix)". */
export function soundQuery(name: string): string {
  return name
    .replace(/\b(slowed|reverb|sped up|speed up|nightcore|tiktok version|tik tok|remix|edit|audio|version|8d)\b/gi, " ")
    .replace(/[()[\]{}|]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

/** A search result counts as the same song only if its title covers the sound's words. */
export function isGoodMatch(sound: string, title: string, artist: string | null): boolean {
  const words = (s: string) => s.toLowerCase().normalize("NFKD").replace(/[^a-z0-9 ]/g, " ").split(/\s+/).filter((w) => w.length > 1);
  const want = words(soundQuery(sound));
  if (!want.length) return false;
  const have = new Set([...words(title), ...words(artist ?? "")]);
  const hit = want.filter((w) => have.has(w)).length;
  return hit / want.length >= 0.75;
}
