// Tracks from any provider: shelves (Discover) and rows (Search). Every external track shows
// its provider, licence and a credit + link to its page, as the providers' terms require.
import { openUrl } from "@tauri-apps/plugin-opener";
import { invoke } from "@tauri-apps/api/core";
import { Download, ExternalLink, ListPlus, Lock, Play } from "lucide-react";
import { api, type UnifiedTrack } from "../lib/api";
import { fmtTime } from "../lib/format";
import { usePlayer } from "../store/player";
import { toast, useUi } from "../store/ui";
import { Artwork, Badge, ScrollRow } from "./ui";

export function ProviderBadge({ t }: { t: Pick<UnifiedTrack, "providerId" | "providerName"> }) {
  if (t.providerId === "soundcloud") return <Badge tone="sc">SoundCloud</Badge>;
  if (t.providerId === "jamendo") return <Badge tone="accent">Jamendo</Badge>;
  return <Badge>Library</Badge>;
}

export function LicenceBadge({ t }: { t: UnifiedTrack }) {
  if (t.providerId === "local") return null;
  const fixed = t.licence.derivatives !== true;
  return (
    <span title={fixed ? "This licence doesn't allow changes: it plays exactly as published (no speed, pitch or effects)." : "Licence allows HumbleBountyHunter's speed, pitch and effects."}
      className="inline-flex items-center gap-1 rounded-md bg-white/[0.05] px-1.5 py-px text-[11.5px] text-white/70">
      {fixed && <Lock className="h-2.5 w-2.5" />}{t.licence.label}
    </span>
  );
}

const canPlay = (t: UnifiedTrack) => t.availability === "playable" || t.availability === "preview";

async function enqueue(t: UnifiedTrack) {
  try {
    const ids = t.providerId === "soundcloud" && t.raw ? await api.scRemember([t.raw]) : await api.providersRemember([t]);
    await usePlayer.getState().enqueue(ids);
    toast(`Queued “${t.title}”`, "info", 1800);
  } catch (e) {
    toast(String(e), "error");
  }
}

/** Horizontal shelf of cards. */
export function TrackShelf({ tracks }: { tracks: UnifiedTrack[] }) {
  const play = usePlayer((s) => s.playUnified);
  return (
    <ScrollRow className="-mx-1 flex gap-3 overflow-x-auto px-1 pb-2">
      {tracks.map((t, i) => (
        <div key={t.id} className={`group w-[164px] shrink-0 ${canPlay(t) ? "" : "opacity-50"}`}>
          <div className="relative">
            <Artwork src={t.artwork} title={t.title} size={164} rounded="rounded-2xl" className="shadow-lg" />
            {canPlay(t) && (
              <button onClick={() => play(tracks, i)} aria-label={`Play ${t.title}`}
                className="absolute bottom-2 right-2 grid h-10 w-10 translate-y-1 place-items-center rounded-full bg-white text-ink-900 opacity-0 shadow-lg transition group-hover:translate-y-0 group-hover:opacity-100">
                <Play className="ml-0.5 h-4 w-4" fill="currentColor" />
              </button>
            )}
            <div className="absolute left-2 top-2"><ProviderBadge t={t} /></div>
          </div>
          <div className="mt-2 truncate text-[13px] font-semibold" title={t.title}>{t.title}</div>
          <div className="truncate text-[12px] text-white/70">{t.artist ?? "Unknown artist"}</div>
          {t.sourceUrl && t.providerId !== "local" && (
            <button className="mt-0.5 flex w-full items-center gap-1 text-left text-[11.5px] text-white/60 hover:text-white/70" onClick={() => openUrl(t.sourceUrl!)} title={t.attribution ?? undefined}>
              <span className="truncate">{t.licence.derivatives !== true && <Lock className="mr-0.5 inline h-2.5 w-2.5" />}{t.licence.label} · {t.providerName}</span> <ExternalLink className="h-2.5 w-2.5 shrink-0" />
            </button>
          )}
        </div>
      ))}
    </ScrollRow>
  );
}

/** Vertical list with provider, licence, attribution and actions. */
export function UnifiedRows({ tracks }: { tracks: UnifiedTrack[] }) {
  const play = usePlayer((s) => s.playUnified);
  const current = usePlayer((s) => s.current);
  return (
    <div className="divide-y divide-white/[0.04]">
      {tracks.map((t, i) => {
        const on = current && t.libraryId === current.id;
        return (
          <div key={t.id} onDoubleClick={() => canPlay(t) && play(tracks, i)}
            className={`group grid grid-cols-[44px_minmax(0,1.6fr)_minmax(0,1fr)_auto_56px_104px] items-center gap-3 rounded-xl px-2 py-2 transition hover:bg-white/[0.04] ${canPlay(t) ? "" : "opacity-45"} ${on ? "bg-accent/10" : ""}`}>
            <Artwork src={t.artwork} title={t.title} size={44} rounded="rounded-lg" />
            <div className="min-w-0">
              <div className={`truncate text-[13.5px] font-medium ${on ? "text-accent2" : ""}`}>{t.title}</div>
              <div className="truncate text-[12px] text-white/70">
                {t.artist ?? "Unknown artist"}
                {t.alsoOn.length > 0 && <span className="ml-2 text-[11.5px] text-white/60" title={t.alsoOn.join(", ")}>also on {t.alsoOn.length} other source{t.alsoOn.length > 1 ? "s" : ""}</span>}
              </div>
            </div>
            <div className="min-w-0 truncate text-[12px] text-white/65">{[t.album, t.genre].filter(Boolean).join(" · ") || "—"}</div>
            <div className="flex items-center gap-1.5">
              <ProviderBadge t={t} />
              <LicenceBadge t={t} />
            </div>
            <div className="text-right text-[12px] tabular-nums text-white/65">{t.duration ? fmtTime(t.duration) : "—"}</div>
            <div className="flex justify-end gap-0.5 opacity-0 transition group-hover:opacity-100">
              {canPlay(t) && <button className="icon-btn h-8 w-8" aria-label={`Play ${t.title}`} onClick={() => play(tracks, i)}><Play className="h-3.5 w-3.5" fill="currentColor" /></button>}
              {canPlay(t) && <button className="icon-btn h-8 w-8" aria-label={`Queue ${t.title}`} onClick={() => enqueue(t)}><ListPlus className="h-3.5 w-3.5" /></button>}
              {t.providerId === "jamendo" && t.licence.downloadAllowed && <button className="icon-btn h-8 w-8" aria-label={`Download ${t.title}`} title="The artist allows downloads: save it to your music folder" onClick={() => invoke("jamendo_download", { extId: t.extId, title: t.title, format: useUi.getState().settings.downloadFormat }).then(() => toast(`Getting “${t.title}”. See Get Music for progress.`, "success")).catch((e) => toast(String(e), "error"))}><Download className="h-3.5 w-3.5" /></button>}
              {t.sourceUrl && <button className="icon-btn h-8 w-8" aria-label={`Open ${t.title} on ${t.providerName}`} title={t.attribution ?? undefined} onClick={() => openUrl(t.sourceUrl!)}><ExternalLink className="h-3.5 w-3.5" /></button>}
            </div>
          </div>
        );
      })}
    </div>
  );
}
