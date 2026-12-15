import { useEffect, useMemo, useRef, useState } from "react";
import { FileText } from "lucide-react";
import { api, type Lyrics } from "../lib/api";
import { usePlayer } from "../store/player";
import { useLivePosition } from "./PlayerBar";

/** Lyrics for a track: `undefined` while loading, `null` when there are none. */
export function useLyrics(trackId: number | undefined): Lyrics | null | undefined {
  const [state, setState] = useState<{ id: number; lyrics: Lyrics | null } | null>(null);
  useEffect(() => {
    if (trackId == null) return;
    let alive = true;
    api.trackLyrics(trackId).then((l) => alive && setState({ id: trackId, lyrics: l })).catch(() => alive && setState({ id: trackId, lyrics: null }));
    return () => { alive = false; };
  }, [trackId]);
  return state && state.id === trackId ? state.lyrics : undefined;
}

/** Index of the line being sung at `pos` (binary search; a hair early reads naturally). */
export function currentLine(lines: Lyrics["lines"], pos: number): number {
  let lo = 0, hi = lines.length - 1, ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if ((lines[mid].t ?? Infinity) <= pos + 0.15) { ans = mid; lo = mid + 1; } else hi = mid - 1;
  }
  return ans;
}

/** Synced lyrics follow the song (click a line to jump there); plain lyrics simply scroll. */
export function LyricsView({ lyrics, height }: { lyrics: Lyrics | null | undefined; height: number }) {
  const pos = useLivePosition(12);
  const seek = usePlayer((s) => s.seek);
  const box = useRef<HTMLDivElement>(null);
  const userAt = useRef(0);
  const idx = useMemo(() => (lyrics?.synced ? currentLine(lyrics.lines, pos) : -1), [lyrics, pos]);
  useEffect(() => {
    const el = box.current?.querySelector<HTMLElement>(`[data-i="${Math.max(idx, 0)}"]`);
    if (!el || !box.current || Date.now() - userAt.current < 4000) return;
    box.current.scrollTo({ top: el.offsetTop - box.current.clientHeight / 2 + el.clientHeight / 2, behavior: "smooth" });
  }, [idx, lyrics]);
  if (lyrics === undefined) return <div style={{ height }} />;
  if (!lyrics || !lyrics.lines.length) {
    return (
      <div className="grid place-items-center text-center" style={{ height }}>
        <div className="max-w-[340px]">
          <FileText className="mx-auto h-6 w-6 text-white/30" />
          <div className="mt-2 text-[13.5px] font-medium text-white/70">No lyrics for this song</div>
          <div className="mt-1 text-[12px] leading-relaxed text-white/40">Put a <b className="text-white/60">.lrc</b> file with the same name next to the song for synced lyrics, or add lyrics to its tags.</div>
        </div>
      </div>
    );
  }
  return (
    <div
      ref={box}
      onWheel={() => (userAt.current = Date.now())}
      onPointerDown={() => (userAt.current = Date.now())}
      className="lyrics-scroll overflow-y-auto pr-2"
      style={{ height }}
      aria-label="Lyrics"
    >
      <div style={{ paddingTop: height / 2 - 18, paddingBottom: height / 2 - 18 }}>
        {lyrics.lines.map((l, i) => {
          const state = !lyrics.synced ? "plain" : i === idx ? "now" : i < idx ? "past" : "next";
          return (
            <button
              key={i}
              data-i={i}
              disabled={!lyrics.synced}
              onClick={() => l.t != null && seek(l.t)}
              className={`lyric-line lyric-${state} block w-full origin-left text-left font-display`}
            >
              {l.text || <span className="text-white/25">♪</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
}
