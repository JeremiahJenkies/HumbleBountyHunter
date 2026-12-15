import type { Lyrics } from "./api";

/** Index of the line being sung at `pos` (binary search; a hair early reads naturally). */
export function currentLine(lines: Lyrics["lines"], pos: number): number {
  let lo = 0, hi = lines.length - 1, ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if ((lines[mid].t ?? Infinity) <= pos + 0.15) { ans = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return ans;
}
