# HumbleBountyHunter 0.4 — full audit

What was examined, what was found (with measurements), what changed, and what is left.

## 1. Audio fidelity

| Finding | Evidence | Change |
|---|---|---|
| Every song ran through the phase vocoder, even at 1.00x with no pitch shift. | Signal path in `renderer.rs` (0.3.1): the stretcher was always in the chain. | At neutral speed/pitch the vocoder is bypassed. A file at the device rate is now **bit-exact** (test `original_speed_at_the_device_rate_is_bit_exact`). |
| Sample-rate conversion (44.1 kHz file → 48 kHz device, the most common case) was done by the vocoder's transposition. | On broadband material the 0.3.1 output correlated only **0.36** with the ideally resampled signal. | New 192-tap Kaiser-windowed sinc resampler (`resample.rs`): error vs ideal **−103 to −123 dB** (100 Hz – 19 kHz), aliasing below −100 dB, flat to ≈20 kHz. Through the whole engine the output matches it to −120 dB (`other_rates_are_converted_cleanly_not_through_the_vocoder`). |
| "Pitch follows speed" (slowed / nightcore, the app's core use) also used the vocoder. | Same path as above. | Now true varispeed resampling, like a turntable (`slowed_with_pitch_following_uses_clean_varispeed`). Tape stop/start is varispeed too. |
| The vocoder's start latency (~120 ms) delayed every play and seek. | `in_lat + out_lat` = 5760 frames at 48 kHz. | Direct path starts within 10 ms (`starting_at_original_speed_has_no_vocoder_latency`). The stretcher is warm-started, latency-aligned, and crossfaded, so switching in and out is seamless and lands back sample-aligned (`stretcher_switches_in_and_out_seamlessly_and_realigns`). |
| A "unity" gain never reached 1.0. | Exponential smoothers stall a few ulps short in f32: the volume stuck at **0.99996**; the limiter release could stall the same way. | Smoothers and the limiter release snap to their target when they stop making progress. |
| Gapless hand-over announced the next song ~120 ms early. | `TrackChanged` was emitted when the next track's first chunk was pulled. | Reported when the new track is actually heard (per-frame track bookkeeping). |
| Loudness normalisation rode the gain during each song. | Adaptive EWMA meter (≈30 s memory), 1.5 s smoothing: quiet intros were boosted, then pulled down. | Each track is measured once in the background (BS.1770-4, exact K-weighting, gating, true peak) and played with **one fixed gain from the first note** (`measured_loudness_gives_one_fixed_gain_from_the_first_note`); track or album mode. Adaptive metering remains only for unmeasured tracks. |
| Dead waveshaping clipper left in `dsp.rs`. | Unused, and forbidden by the audio rules. | Removed. |

CPU (offline render, 44.1 kHz source to 48 kHz): 1.00x 18.3 → **12.2 ms** per second of audio; slowed 0.80x 17.9 → **12.0 ms**. Pitch-preserving speed changes cost a little more (resampler + vocoder, 22 ms), the price of no longer abusing the vocoder for rate conversion.

## 2. Interface and experience

- **Synced lyrics** (`.lrc` beside the song, case-insensitive, or embedded tags; offsets, repeated timestamps, word timings): highlighted, auto-centred, click to seek.
- **Now Playing** backdrop and artwork glow take the cover's colours (computed in Rust); **Lossless / Hi-Res** and live **signal-path** badges.
- **Command palette (Ctrl+K)**: pages, songs, playlists, speed presets, Original Audio, pitch mode, sleep timer, Gaming Mode, mini player.
- **Sleep timer** with a 30 s fade, or stop at the end of the song (gapless hand-over is held back so the next song never starts).
- **Media keys, headset buttons and the Windows media overlay** (SMTC) with title, artist and cover.
- Horizontal shelves gained hover arrows; the home stat shows the real sound mode (Untouched / Vinyl / Pitch kept / Original).
- Settings → Audio: normalise by track or album, background measurement with progress, live signal-path readout; engine descriptions corrected.

## 3. Performance

- Covers in lists, grids and blurred backgrounds were full-size originals (often 1000–3000 px, ~36 MB decoded each at 3000 px). A `thumb:` protocol now serves cached 96–768 px JPEGs, generated off the UI thread, at most three at a time.
- Six less-visited pages load on demand (main bundle 657 → 575 kB).
- Normal playback uses about a third less CPU (see above); the stretcher is idle at 1.00x.

## 4. Bugs fixed

- Jamendo artwork was blocked by the content security policy.
- Unity gain stalled below 1.0 (above).
- Early gapless track-change events (above).

## 5. Rename

Product name, window and tray titles, phone remote, Discord text and icon are now HumbleBountyHunter. The app identifier stays `app.sonora.player`, so the library, settings and WebView data carry over. The NSIS installer removes the old "SONORA" entry silently first (app data kept, running copy closed, "start with Windows" carried over); the MSI upgrade code is pinned to the old one.

## 6. Not done yet (recommended next)

- **Crossfade between songs** (needs two decoder chains mixed in the engine).
- **WASAPI exclusive mode** for true bit-perfect output past the Windows mixer (see `docs/WASAPI_EXCLUSIVE.md`).
- **Loudness compensation** at low volume (equal-loudness contour).
- **Duplicate finder and missing-file cleanup** in the library.
- Lyrics editor / timing nudge, and per-song lyric offsets.
- Verify on Windows: the installer's SONORA → HumbleBountyHunter upgrade, media overlay cover art, and thumbnail protocol (compiled and unit-tested here, not run on Windows).
