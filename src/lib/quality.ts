// How good a file really is: its format and bitrate, checked against how high its treble goes
// (measured in the background, see engine/src/features.rs).
import type { Track } from "./api";

export interface Quality { label: string; tone: "good" | "neutral" | "warn" | "bad"; title: string }

const LOSSLESS = /\.(flac|wav|aiff?|alac)$/i;

export function quality(t: Pick<Track, "source" | "path" | "bitrate" | "cutoff">): Quality | null {
  if (t.source !== "local" || !t.path) return null;
  const lossless = LOSSLESS.test(t.path);
  const kbps = t.bitrate ?? 0;
  const fmt = t.path.split(".").pop()!.toUpperCase();
  const claim = lossless || kbps >= 224;
  // Encoders at about 128 kbps cut everything above 15–16.5 kHz. A file that claims more but
  // stops there was made from one of those. (Dark music can end lower by itself.)
  if (claim && t.cutoff != null && t.cutoff > 14_800 && t.cutoff < 16_800) {
    return { label: "Converted", tone: "warn", title: `${fmt}${lossless ? "" : `, ${kbps} kbps`}, but its treble stops at ${(t.cutoff / 1000).toFixed(1)} kHz: most likely converted from a file of about 128 kbps.` };
  }
  if (lossless) return { label: "Lossless", tone: "good", title: `${fmt}: every detail of the recording.` };
  if (!kbps) return null;
  if (kbps >= 224) return { label: "High", tone: "good", title: `${fmt}, ${kbps} kbps` };
  if (kbps >= 150) return { label: "Good", tone: "neutral", title: `${fmt}, ${kbps} kbps` };
  return { label: "Low", tone: "bad", title: `${fmt}, ${kbps} kbps: treble and detail are missing. A better copy would sound clearer, above all when slowed down.` };
}
