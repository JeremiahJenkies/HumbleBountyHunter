// How one song runs into the next: overlap, beat matching, best parts only, one tempo for all.
import { Blend } from "lucide-react";
import { useEffect, useState } from "react";
import { useMixing, usePlayer } from "../store/player";
import { useUi } from "../store/ui";
import { speedFor } from "../lib/tempo";
import { fmtSpeed } from "../lib/format";
import { Popover } from "./Popover";
import { Slider, Toggle } from "./ui";

const PARTS = [0, 20, 30, 45, 60];

export function BlendButton() {
  const on = useUi((s) => s.settings.crossfadeSecs > 0 || s.settings.mainPartsSecs > 0 || s.settings.targetBpm > 0);
  return <Popover label="Blend songs" title="Blend songs, best parts, one tempo" icon={<Blend className="h-4 w-4" />} active={on} width={344}>{() => <BlendControls />}</Popover>;
}

export function BlendControls() {
  const s = useUi((x) => x.settings);
  const bpm = usePlayer((x) => x.current?.bpm ?? null);
  const [secs, setSecs] = useState(s.crossfadeSecs);
  const [target, setTarget] = useState(s.targetBpm || 140);
  useEffect(() => setSecs(s.crossfadeSecs), [s.crossfadeSecs]);
  useEffect(() => { if (s.targetBpm) setTarget(s.targetBpm); }, [s.targetBpm]);
  const to = speedFor(bpm, target);
  const row = "flex items-center justify-between gap-4";
  const note = "mt-0.5 block text-[12px] leading-snug text-white/65";
  return (
    <div className="space-y-4 text-[13px]">
      <section>
        <div className={row}><span className="font-medium">Songs overlap</span><span className="font-display font-semibold tabular-nums text-accent2">{secs ? `${secs} s` : "Off"}</span></div>
        <Slider label="Seconds songs overlap" min={0} max={12} step={1} value={secs} onChange={setSecs} onCommit={(v) => void useMixing({ crossfadeSecs: v })} />
        <div className={`${row} mt-2 ${secs ? "" : "opacity-45"}`}>
          <span>Line up the beats<span className={note}>When both songs have a similar tempo</span></span>
          <Toggle label="Line up the beats" on={s.autoMix} onChange={(v) => void useMixing({ autoMix: v })} />
        </div>
        <div className={`${row} mt-2.5 ${secs ? "" : "opacity-45"}`}>
          <span>Keep albums as they are</span>
          <Toggle label="Keep albums as they are" on={s.keepAlbums} onChange={(v) => void useMixing({ keepAlbums: v })} />
        </div>
      </section>
      <section className="border-t border-white/[0.09] pt-4">
        <span className="font-medium">Best parts only</span>
        <span className={note}>Plays the chorus or main part of every song, then moves on</span>
        <div className="mt-2 flex gap-1.5">
          {PARTS.map((n) => <button key={n} aria-pressed={s.mainPartsSecs === n} className={`chip flex-1 justify-center px-0 ${s.mainPartsSecs === n ? "chip-on" : ""}`} onClick={() => void useMixing({ mainPartsSecs: n })}>{n ? `${n} s` : "Off"}</button>)}
        </div>
      </section>
      <section className="border-t border-white/[0.09] pt-4">
        <div className={row}>
          <span><span className="font-medium">One tempo for every song</span><span className={note}>{s.targetBpm && !bpm && usePlayer.getState().current ? "This song's tempo isn't known, so it plays as it is" : bpm && to ? `This song: ${Math.round(bpm)} bpm, so ${fmtSpeed(to)}` : "Good for training or a steady mood"}</span></span>
          <Toggle label="One tempo for every song" on={s.targetBpm > 0} onChange={(v) => void useMixing({ targetBpm: v ? target : 0 })} />
        </div>
        <div className="mt-2 flex items-center gap-3">
          <Slider label="Target tempo" min={70} max={190} step={1} value={target} onChange={setTarget} onCommit={(v) => { if (s.targetBpm) void useMixing({ targetBpm: v }); }} />
          <span className="w-[62px] shrink-0 text-right font-display font-semibold tabular-nums">{target} bpm</span>
        </div>
      </section>
    </div>
  );
}
