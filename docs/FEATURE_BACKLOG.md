# SONORA feature backlog

Ideas beyond the spec, scored for value (V) and effort (E), 1–5. Picked up when they fit the
current phase. ★ = recommended next to its phase.

## Audio
1. ★ Per-track memory of speed/pack ("this song always plays slowed") — V5 E2 (Phase 3)
2. ★ BPM + key detection, shown in Now Playing; key-lock pitch shifting in semitones of the detected key — V4 E3
3. Auto speed to target BPM for workouts/running — V4 E2
4. Crossfade and smart transitions (beat-matched fade at speed) — V4 E3
5. Spectrum A/B overlay of Original vs Processed — V3 E2 (Phase 2)
6. Room correction import (REW/AutoEQ headphone profiles) — V4 E2 (Phase 2, uses parametric EQ)
7. Loudness-matched pack comparison (packs auditioned at equal LUFS) — V3 E1
8. Offline export of a processed track (local files whose licence allows it only) — V5 E3
9. "Make it TikTok-ready" 15/30/60 s clip export with chosen pack — V4 E3
10. Sleep timer with gentle fade — V3 E1
11. Mono/balance accessibility switch for one-ear listening — V2 E1
12. Headphone vs speaker auto-profile per output device — V4 E2

## Discovery & library
13. ★ Radio from a song (provider-agnostic, by genre/tags/BPM) — V5 E3 (Phase 4)
14. Lyrics display where a licensed source/API exists (LRC files locally) — V3 E2
15. Duplicate finder across providers with "prefer local" — V3 E2
16. Mood tags auto-suggested from audio features — V3 E3
17. Drag a file onto the window to play instantly — V3 E1
18. Recently played timeline with resume position for long tracks — V3 E1

## Social & stats
19. ★ Wrapped share card designer (glass styles, pack badges) — V4 E2 (Phase 6)
20. Listening streaks and achievements — V3 E2
21. Discord "Listen along" button linking to the track's legal source — V3 E2
22. Pack sharing via code/link (exports settings only, never audio) — V4 E1

## UX & performance
23. ★ Command palette (Ctrl+K): play, search, apply pack, open settings — V4 E2
24. Global media overlay (in-game mini HUD) for Gaming Mode — V3 E3
25. Keyboard shortcut for A/B Original — V3 E1
26. Smooth theme transitions + seasonal theme packs — V2 E1
27. Start-up time budget (< 1.5 s to interactive) with a CI check — V3 E2
28. Crash/diagnostic report bundle (opt-in, local file) — V3 E1
29. Accessibility: full keyboard nav audit, reduced motion, high-contrast theme — V4 E2
30. Portable mode (settings beside the exe) — V2 E1
31. Auto-update channel selection (stable/beta) — V3 E2
32. Phone as remote via QR pairing (part of ALT-3) — V5 E3
33. Opt-in WASAPI exclusive "bit-perfect" output (see `WASAPI_EXCLUSIVE.md`) — V3 E4
34. Parametric EQ presets + import AutoEQ headphone curves into the 8 bands — V4 E2
35. Whole-track reverse for local files (decode to a temp file in the background, then play it) — V3 E3
36. Beat-synced glitch and echo times once BPM detection (item 2) lands — V4 E2
37. Share packs as a short code (settings only) — V4 E1

## From the 0.4 audit

- **Crossfade between songs** (0–12 s, smart fades that skip silence): needs two decoder/resampler chains mixed in the engine.
- **Loudness compensation at low volume**: gentle equal-loudness (ISO 226) bass/treble lift that follows the volume control.
- **Library health**: duplicate finder (same audio hash / same title-artist-duration), missing-file cleanup, artwork gaps.
- **Lyrics editor**: nudge timing, per-song offset, write a `.lrc` beside the song.
- **Album-aware gapless crossfades off**: never crossfade inside a gapless album.
- **True-peak aware boost**: cap normalisation boost by measured true peak (now stored) to avoid limiting very dynamic tracks.

## From phases 7 and 9 (0.5.0)

- **Close WebView2 completely in tray-only mode**: needs a hidden native window of our own for
  the Windows media overlay (SMTC is tied to a window), then the main window can be destroyed
  and rebuilt on open. Only the engine's own memory would be left while in the tray.
- **WebView2 low-memory target while hidden** (`MemoryUsageTargetLevel = Low`): cheap extra
  saving whenever the window is in the tray, even without unloading.
- **Zero-latency start on the stretcher**: after a seek while slowed with pitch kept there is
  about 0.1 s of silence (the vocoder's latency). Pre-roll from the decoder before the seek point
  would let the first note start at once.
- **Update channels** (stable/beta) on top of the signed updater — V3 E2.
- **Code-signing certificate** for the installer, so SmartScreen stops warning.

