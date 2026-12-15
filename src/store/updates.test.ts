import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-updater", () => ({ check: vi.fn() }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: vi.fn() }));
vi.mock("./player", () => ({ flushSession: vi.fn(async () => {}) }));

import { noteLines } from "./updates";

describe("release notes", () => {
  it("turns the Markdown release text into short plain lines", () => {
    const md = "# HumbleBountyHunter 0.5.0\n\n## Updates\n- **In-app updates** from `Settings`\n* Tray-only playback\n\n";
    expect(noteLines(md)).toEqual(["Updates", "• In-app updates from Settings", "• Tray-only playback"]);
    expect(noteLines(undefined)).toEqual([]);
    expect(noteLines("- a\n- b\n- c", 2)).toEqual(["• a", "• b"]);
    // The manual-install paragraph is for the download page, not the in-app notes.
    expect(noteLines("**Install:** download the setup below\n- New thing")).toEqual(["• New thing"]);
    expect(noteLines("- " + "x".repeat(300))[0].length).toBe(158);
  });
});
