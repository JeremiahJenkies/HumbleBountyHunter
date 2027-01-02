// What differs between Windows and the Mac in the interface.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "./api";

export const isMac = typeof navigator !== "undefined" && /Mac/i.test(navigator.platform || navigator.userAgent);

const MAC: Record<string, string> = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Super: "⌘", Cmd: "⌘" };
const KEYS: Record<string, string> = { Right: "→", Left: "←", Up: "↑", Down: "↓", BracketRight: "]", BracketLeft: "[" };
/** A system-wide shortcut the way people write it on their system. */
export function shortcutLabel(accel: string, mac = isMac): string {
  const keys = accel.split("+").map((k) => k.replace(/^(Digit|Key)(?=.)/, ""));
  return mac ? keys.map((k) => MAC[k] ?? KEYS[k] ?? k).join("") : keys.join("+");
}
/** Shortcut inside the app that uses Ctrl on Windows and Command on the Mac. */
export const appKey = (k: string): string => (isMac ? `⌘${k}` : `Ctrl ${k}`);

/** The Mac's web view doesn't know "-webkit-app-region: drag", so move the window ourselves. */
export function enableDragging(): () => void {
  if (!isMac || !isTauri) return () => {};
  const down = (e: MouseEvent) => {
    const t = e.target as HTMLElement;
    if (e.button !== 0 || e.detail > 1 || !t.closest?.(".drag") || t.closest(".no-drag, button, input, select, a, [role=slider]")) return;
    e.preventDefault();
    getCurrentWindow().startDragging().catch(() => {});
  };
  window.addEventListener("mousedown", down);
  return () => window.removeEventListener("mousedown", down);
}
