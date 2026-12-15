// In-app updates: signed releases from GitHub (Tauri updater). Checking is opt-out in
// Settings → About; installing always waits for the user.
import { create } from "zustand";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { flushSession } from "./player";

export type UpdateStatus = "idle" | "checking" | "none" | "available" | "downloading" | "installing" | "error";

interface UpdateState {
  status: UpdateStatus;
  version?: string;
  notes?: string;
  date?: string;
  /** 0–1 while downloading (undefined when the size is unknown). */
  progress?: number;
  error?: string;
  /** Shown instead of "latest version" when the newest release carries no update manifest. */
  note?: string;
  checkedAt?: number;
  check: (quiet?: boolean) => Promise<void>;
  install: () => Promise<void>;
}

let pending: Update | null = null;

export const useUpdates = create<UpdateState>((set, get) => ({
  status: "idle",
  async check(quiet = false) {
    const s = get().status;
    if (s === "checking" || s === "downloading" || s === "installing") return;
    set({ status: "checking", error: undefined, note: undefined });
    try {
      const u = await check({ timeout: 20_000 });
      pending = u;
      if (u) set({ status: "available", version: u.version, notes: u.body ?? undefined, date: u.date ?? undefined, checkedAt: Date.now() });
      else set({ status: "none", checkedAt: Date.now() });
    } catch (e) {
      const error = String(e);
      // The newest release has no update manifest (published without signing): nothing to install.
      if (/valid release JSON/i.test(error)) set({ status: "none", note: "No update has been published yet.", checkedAt: Date.now() });
      // A quiet start-up check says nothing when offline; the About page shows the reason.
      else set({ status: quiet ? "idle" : "error", error, checkedAt: Date.now() });
    }
  },
  async install() {
    if (!pending || get().status !== "available") return;
    set({ status: "downloading", progress: 0, error: undefined });
    let total = 0;
    let got = 0;
    try {
      await flushSession();
      await pending.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? 0;
        else if (ev.event === "Progress") {
          got += ev.data.chunkLength;
          set({ progress: total ? Math.min(1, got / total) : undefined });
        } else if (ev.event === "Finished") set({ status: "installing", progress: 1 });
      });
      // Windows closes the app while the installer runs; elsewhere, restart into the new version.
      await relaunch();
    } catch (e) {
      set({ status: "error", error: String(e) });
    }
  },
}));

/** Release notes as short plain lines (the release text is Markdown). */
export function noteLines(md: string | undefined, max = 8): string[] {
  if (!md) return [];
  return md
    .split("\n")
    .map((l) => l.replace(/^#+\s*/, "").replace(/^[-*]\s+/, "• ").replace(/\*\*(.+?)\*\*/g, "$1").replace(/`([^`]+)`/g, "$1").trim())
    .filter((l) => l && !/^(HumbleBountyHunter )?\d+\.\d+\.\d+$/.test(l) && !/^Install:/i.test(l))
    .map((l) => (l.length > 160 ? `${l.slice(0, 157).trimEnd()}…` : l))
    .slice(0, max);
}
