# SONORA roadmap

Phases run in dependency order. Each phase is finished, tested and reported before the next.
IDs refer to `SONORA_MASTER_SPEC.md`.

| Phase | Name | Contents | Depends on | Status |
|---|---|---|---|---|
| 1 | Audio foundation | A1–A7: RT-safe output, LUFS normalisation, true-peak limiter, Original Audio bypass, dropout counters/tests, coefficient glide, distortion fix | — | **DONE** (2026-12-14) |
| 2 | Professional audio | P1 parametric EQ, P2 response graph, P3 quality panel (format/bit depth), P4 native sample rate, P5 exclusive-mode findings, P6 diagnostics export | 1 (glide, limiter) | **DONE** (2026-12-14) |
| 3 ← NEXT | Viral Audio & Audio Packs | V3 new engine stages (delay, saturation, width, modulation, tape stop, reverse, glitch) → V1/V1b built-in packs → V2 per-pack tests → V5/V6 editor, custom & favourite packs → V8 link packs to playlists | 1, 2 (parametric EQ used by packs) | TODO |
| 4 | Providers & discovery | M1/M2 provider trait + unified model → L1 licence store → local + SoundCloud adapters → J1 Jamendo → U1 universal search → D1 Discover | — (parallel to 3 if needed) | TODO; Jamendo needs `client_id`, SoundCloud needs app approval |
| 5 | Library | LB1 watched folders, LB2 TikTok data-export import (ALT-1), LB3 queue/smart playlists/artwork, LB4 add-to-playlist redesign | 4 (matching against providers for LB2) | TODO |
| 6 | Stats, Wrapped, profiles | W1 stats → W2 Wrapped (needs pack usage from 3) → PR1 local profiles → DC1 Discord Rich Presence → TH1 themes | 3, 5 | TODO; Discord application ID needed |
| 7 | Performance & Lite mode | LT1 Lite mode + tray-only engine (ALT-2), LT2 optimisation toggles, memory/CPU profiling | 1–6 | TODO |
| 8 | Cross-device | X1 LAN companion PWA (ALT-3), X2 LAN file sharing; **decision point**: hosted backend for accounts/sync/public profiles/Top listener (ALT-4) | 6, 7 | TODO; needs owner decision |
| 9 | Polish & release | Windows test matrix, device-switching tests, installer + auto-update, UI refinements, 0.3.0 release | all | TODO |

## Phase 2 delivered

- `engine/src/tone.rs`: one `ToneChain` (shelves, graphic EQ, 8-band parametric EQ, cut filters)
  used by the renderer *and* by `response_curve`, so the graph is the real filter response.
- `engine/src/params.rs`: `PeqBand`/`PeqKind` (bell, shelves, low/high-pass, notch; 20 Hz–20 kHz,
  ±18 dB, Q 0.1–10), graphic/parametric mode; headroom counts parametric boosts.
- `engine/src/dsp.rs`: Q-aware shelves and pass filters, notch, `magnitude_db`.
- `engine/src/source.rs`: `probe_info` (codec, rate, bit depth for lossless, channels, avg kbps).
- `engine/src/output.rs` + `lib.rs`: native-rate output (`set_preferred_rate`) with fallback.
- Backend: `eq_response`, `audio_track_info`, `peq`/`eqParametric` params, *Match source sample
  rate* applied on each explicit track load.
- UI: `EqGraph` (live spectrum, engine curve, draggable band points, scroll = Q, double-click =
  flatten), Graphic/Parametric switch, per-band editor; diagnostics gained file format,
  resampling, processing chain, event log and *Copy report*.
- `docs/WASAPI_EXCLUSIVE.md` findings and decision.
- Tests: parametric boost/notch/disable in the rendered audio, curve matches settings, file info
  is real (lossless bit depth, no bit depth for MP3).

## Phase 1 delivered

- `engine/src/dsp.rs`: biquad coefficient glide; `Loudness` (BS.1770 K-weighted, gated);
  `Limiter` (look-ahead true-peak, −1 dBTP); denormal guard in reverb.
- `engine/src/renderer.rs`: new chain (normalisation → auto headroom → tone → filters → 8D →
  reverb → balance → limiter → volume/fades); neutral/bypass glide; diagnostics publishing.
- `engine/src/output.rs`: FTZ/DAZ, pre-sized buffers, missed-callback and load metering.
- `engine/src/lib.rs`: `Diag`/`Diagnostics`, bounded control channel.
- `engine/src/params.rs`: `bypass`, `auto_headroom`.
- Backend `audio_diagnostics` command, `bypass`/`autoHeadroom` params (bypass never restored).
- UI: A/B "Original" button in the player bar, Original Audio + auto headroom toggles, live
  Audio diagnostics card in Settings → Audio.
- Tests: 8 new (limiter ceiling, headroom, bypass, click-free bypass, EQ glide, LUFS match,
  real-time budget, DSP unit tests). All 27 engine tests pass.
