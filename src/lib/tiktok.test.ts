import { describe, expect, it } from "vitest";
import { isGoodMatch, parseSoundLink, parseTikTokExport, soundQuery } from "./tiktok";

// Shaped like TikTok's JSON export: Activity → "Favorite Sounds" / "Like List".
const OLD = {
  Activity: {
    "Favorite Sounds": { FavoriteSoundList: [
      { Date: "2026-11-02 21:14:03", Link: "https://www.tiktok.com/music/Snowfall-Slowed-7123456789012345678" },
      { Date: "2026-11-01 10:00:00", Link: "https://www.tiktok.com/music/original-sound-7000000000000000001" },
      { Date: "2026-11-01 10:00:00", Link: "https://www.tiktok.com/music/Snowfall-Slowed-7123456789012345678" },
    ] },
    "Like List": { ItemFavoriteList: [{ Date: "2026-10-01", Link: "https://www.tiktokv.com/share/video/1/" }, { Date: "2026-10-02", Link: "https://www.tiktokv.com/share/video/2/" }] },
  },
};
// Newer exports use lower-case keys in places.
const NEW = { "Your Activity": { "Favorite Sounds": { FavoriteSoundList: [{ date: "2026-12-01", link: "https://www.tiktok.com/music/Lo%C3%AFc-Nottet-Mood-7300000000000000009?lang=en" }] } } };

describe("TikTok export import", () => {
  it("reads favourite sounds, skips duplicates and counts liked videos", () => {
    const r = parseTikTokExport(OLD);
    expect(r.sounds.map((s) => s.name)).toEqual(["Snowfall Slowed", "original sound"]);
    expect(r.sounds[1].original).toBe(true);
    expect(r.likedVideos).toBe(2);
  });
  it("handles newer key spellings and encoded names", () => {
    const r = parseTikTokExport(NEW);
    expect(r.sounds[0].name).toBe("Loïc Nottet Mood");
    expect(r.sounds[0].id).toBe("7300000000000000009");
  });
  it("parses sound links", () => {
    expect(parseSoundLink("https://www.tiktok.com/music/x-123")).toBeNull();
    expect(parseSoundLink("https://www.tiktok.com/music/Night-Drive-7111111111111111111")?.name).toBe("Night Drive");
  });
  it("matches only real title matches", () => {
    expect(soundQuery("Snowfall Slowed reverb")).toBe("Snowfall");
    expect(isGoodMatch("Snowfall Slowed", "Snowfall", "Øneheart")).toBe(true);
    expect(isGoodMatch("Night Drive Synthwave", "Drive", "Someone")).toBe(false);
  });
});
