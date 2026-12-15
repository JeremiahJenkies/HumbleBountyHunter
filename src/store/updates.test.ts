import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-updater", () => ({ check: vi.fn() }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: vi.fn() }));
vi.mock("./player", () => ({ flushSession: vi.fn(async () => {}) }));

import { check } from "@tauri-apps/plugin-updater";
import { noteLines, useUpdates } from "./updates";

describe("update check", () => {
  it("treats a release without an update manifest as nothing to install", async () => {
    vi.mocked(check).mockRejectedValueOnce("Could not fetch a valid release JSON from the remote");
    await useUpdates.getState().check();
    expect(useUpdates.getState()).toMatchObject({ status: "none", note: "No update has been published yet." });
  });
  it("reports other failures, but stays quiet at start-up", async () => {
    vi.mocked(check).mockRejectedValueOnce("error sending request");
    await useUpdates.getState().check();
    expect(useUpdates.getState()).toMatchObject({ status: "error", error: "error sending request" });
    vi.mocked(check).mockRejectedValueOnce("error sending request");
    await useUpdates.getState().check(true);
    expect(useUpdates.getState().status).toBe("idle");
  });
});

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
