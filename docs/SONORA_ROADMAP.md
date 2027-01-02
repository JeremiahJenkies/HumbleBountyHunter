# SONORA roadmap

Phases run in dependency order. Each phase is finished, tested and reported before the next.
IDs refer to `SONORA_MASTER_SPEC.md`.

| Phase | Name | Contents | Depends on | Status |
|---|---|---|---|---|
| 1 | Audio foundation | A1–A7: RT-safe output, LUFS normalisation, true-peak limiter, Original Audio bypass, dropout counters/tests, coefficient glide, distortion fix | — | **DONE** (2026-12-14) |
| 2 | Professional audio | P1 parametric EQ, P2 response graph, P3 quality panel (format/bit depth), P4 native sample rate, P5 exclusive-mode findings, P6 diagnostics export | 1 (glide, limiter) | **DONE** (2026-12-14) |
| 3 | Viral Audio & Audio Packs | V3 new engine stages (delay, saturation, width, modulation, tape stop, reverse, glitch) → V1/V1b built-in packs → V2 per-pack tests → V5/V6 editor, custom & favourite packs → V8 link packs to playlists | 1, 2 (parametric EQ used by packs) | **DONE** (2026-12-14) |
| 4 | Providers & discovery | M1/M2 provider trait + unified model → L1 licence store → local + SoundCloud adapters → J1 Jamendo → U1 universal search → D1 Discover | — | **BUILT** (2026-12-14); Jamendo live test needs a `client_id`, SoundCloud needs app approval |
| 5 | Library | LB1 watched folders, LB2 TikTok data-export import (ALT-1), LB3 queue/smart playlists/artwork, LB4 add-to-playlist redesign | 4 (matching against providers for LB2) | TODO |
| 6 | Stats, Wrapped, profiles | W1 stats → W2 Wrapped (needs pack usage from 3) → PR1 local profiles → DC1 Discord Rich Presence → TH1 themes | 3, 5 | **DONE** (2026-12-14); Discord needs the user's app ID |
| 7 | Performance & Lite mode | LT1 Lite mode + tray-only engine (ALT-2), LT2 optimisation toggles, memory/CPU profiling | 1–6 | **DONE** (2026-12-15) |
| 8 | Cross-device (local) | X1 LAN companion PWA (ALT-3), X2 LAN file sharing; **decision point**: hosted backend for accounts/sync/public profiles/Top listener (ALT-4) | 6, 7 | **DONE** (LAN); owner chose local-only, no server |
| 9 | Polish & release | Windows test matrix, device-switching tests, installer + auto-update, UI refinements, 0.5.0 release | all | **DONE** (2026-12-15); manual matrix rows need real PCs |

## 0.6.0: memory, two modes, downloads, themes

- **Memory.** `scripts/bench/windows.mjs` (workflow "Memory benchmark") measures the real app on
  Windows; `cargo run --release --example memory` measures the engine's heap. Tray-only mode now
  destroys the WebView (`headless.rs`); media keys live on a small hidden window of their own.
  Echo/reverse/glitch buffers are lent to the audio thread by the decoder thread only while used
  (`fx::Tapes`). Embedded covers are hidden from the decoder (`lean.rs`).
- **Modes.** `appMode` is asked once (`Welcome.tsx`). Spotify (`spotify.rs`, `store/spotify.ts`)
  uses the listener's own client ID with PKCE, and Spotify's Web Playback SDK or a Connect device.
  Spotify audio never reaches the engine and is never mixed with other sources (Spotify policy).
- **Get Music.** `downloads.rs`: Internet Archive items with an open licence, Jamendo tracks whose
  artist allows downloads, direct links. Streaming sites are refused. `convert.rs`: streaming
  FLAC / MP3 / WAV conversion into Artist/Album/NN - Title. MP3 uses LAME (LGPL, via
  `mp3lame-encoder`).
- **Themes.** `lib/theme.ts` (format, checks), `Loader.tsx`, `docs/THEMES.md` (also the in-app
  instructions for an AI), `examples/themes/`.
- Not tested: Spotify with a real account.

## 0.5.1: gaps against the original request

- Playlists link to a speed and an equalizer as well as an Audio Pack (`playlistTweaks`,
  `onPlayContext` in `packs.ts`); the previous sound survives restarts and tray-only mode.
- Custom packs carry the 10-band graphic EQ (`AudioPack.eq`, `packChange`). Parametric EQ is not
  saved in packs. The phone remote lists built-in packs only.
- Jamendo sort orders (popular, newest) in universal search, mapped per endpoint.
- Still not done: "Top listener" rankings and synced accounts (need a server; owner chose
  local-only), SoundCloud artist profiles (needs app approval), live Jamendo and Discord tests.

## Phase 9 delivered (0.5.0)

- Device switching: changing output device, or a reconnect after a driver reset or unplug,
  resumes from the first sample not yet heard at the new device's rate, with a short fade-in;
  pauses and tape stops stay paused. Engine tests prove exact-sample continuity.
- Found by those tests and fixed: starting mid-song on the stretcher (load, seek or device
  switch while slowed with pitch kept) clicked once the vocoder's latency had passed; and a
  speed change while paused after a seek began with the vocoder's latency gap.
- In-app updates: Tauri updater with signed releases (`requireSignedVersion`), Settings → About
  (check, notes, install and restart), automatic start-up check, title-bar chip; CI signs and
  publishes `latest.json`. Releases now come from the public repo
  JeremiahJenkies/HumbleBountyHunter.
- Installer: neon sidebar and header art (`scripts/installer_art.py`), installer icon.
- UI: keyboard focus visible on every control.
- `docs/TEST_MATRIX.md`: what is automated, and the manual checklist for real Windows PCs.

## Phase 7 delivered

- Tray-only playback (ALT-2 b): optional "Unload the interface in the tray". The WebView is
  emptied (a blank page) while hidden and the Rust side keeps the queue going: next/previous,
  shuffle, repeat, gapless, play counts, tray, media keys, shortcuts and the mini player. The
  interface takes the queue back without a gap when reopened. The window itself stays, because
  the Windows media overlay is tied to it; fully closing WebView2 is in the backlog.
- Settings → Performance shows live memory of the app (engine, library, tray) and of its
  WebView2 processes, and CPU, polled only while it is on screen.
- Idle CPU: the position bar, band meters and visualiser stop their animation loops while
  paused instead of redrawing at 60 fps.

## Phase 8 delivered (local-only, by the owner's decision)

- `src-tauri/src/remote.rs` + `remote.html`: phone remote served on the LAN (tiny_http, port
  47900+), off by default. Pairing by QR link (one-time code) or 6-digit PIN; 48-hex tokens kept
  in settings; 5 wrong PINs → 60 s lock; every API call needs the token.
- Phone app (installable PWA): now playing with art, seek, play/pause/next/previous, speed,
  volume, Original A/B, like, Audio Packs by category, library search → play, send songs to the
  PC with progress, save local songs to the phone.
- Wi-Fi sharing: uploads go to Music/SONORA Inbox (a library folder; the watcher imports them),
  audio files only, sanitised names, never overwrites, 600 MB cap. Downloads: local library
  files only — Jamendo/SoundCloud streams are never shared.
- Queue-aware commands are forwarded to the app's player (`remote-command`), so the queue stays
  correct; params changes save and sync to every window.
- Settings → Phone & Wi-Fi: on/off, QR code, address, PIN, paired devices, forget all, inbox.
- Tests: upload name sanitising (path traversal, non-audio), URL decoding, PIN/token format;
  phone UI walked through in a browser (pair, controls, pack, library play, send screen).
- Not live-tested yet: a real phone over Wi-Fi to a Windows PC (Windows Firewall prompt).

## Phase 6 delivered

- 30 more TikTok-style packs (82 total) in 8 categories: Slowed & Aesthetic, Fast & Energetic,
  Phonk & Funk, Moods & Edits, Rooms & Places, Special Effects, Audio Enhancement, More TikTok
  Styles. Every pack passes the "really changes the audio" engine test.
- Stats: DB v3 records the Audio Pack with each play; `stats.rs` summary (minutes, songs,
  artists, days, streak, peak hour, by-hour/day, top songs/artists/genres/packs, favourite speed,
  share at changed speed, new discoveries, recommended songs). Local-time periods (`periods.ts`).
- Wrapped page: last/this week, month, year; top song hero, #1 artist with share, favourite
  speed, top pack, peak hour chart, your sound + packs to try next, recommended songs; sidebar
  dot when last week's Wrapped is ready.
- Profile: name, picture (cropped/resized locally), banner image or gradient, bio, show-library
  toggle, all-time stats, playlists, recent favourites, favourite packs; title-bar profile chip.
- Discord Rich Presence (`discord.rs`, IPC): "Listening to SONORA", song, artist · pack · speed,
  live progress bar, "Listen to this track" button for Jamendo/SoundCloud; reconnects when
  Discord restarts; Settings → Sources & Discord.
- Appearance: 5 themes, 10 accents + custom two-colour picker, backgrounds (aurora, mesh, solid,
  album art), glass blur, panel transparency, corner style, interface size.
- Performance: Lite mode (no blur/shadows/ambient/animations, solid background, visualiser ≤ 30
  fps), visualiser frame rate, animations, visualiser on/off.
- Tests: listening summary (period bounds, streak, peak hour, top pack, favourite speed,
  discoveries, recommendations), local-time periods.
- Not done here: online accounts (profiles across devices, others' libraries, listener
  rankings) → Phase 8 decision; Wrapped share image → backlog.

## Phase 5 delivered so far (LB1, LB2, LB4)

- `src-tauri/src/watcher.rs`: watched library folders (notify, 1.5 s debounce). New, changed,
  renamed/moved (matched by content hash: playlists and history survive) and deleted files or
  whole folders update the library live; toggle in Settings → Library; toast on changes.
- Add to playlist picker redesigned from the owner's reference: search, inline new playlist,
  "Saved in" (incl. Favourites) with ticks, "Recently updated", staged until Done, partial (−)
  state for multi-select, no duplicates (`playlist_membership`, `playlist_set_membership`).
- TikTok Favourites page: imports TikTok's official JSON export (old and new key spellings),
  reads favourite-sound names from their links, matches them to your library and Jamendo with a
  strict title check, play matches / save as playlist / match again. Liked videos are counted
  but can't be matched (the export has no sound info, and SONORA doesn't scrape TikTok).
- Tests: watcher add/rename/delete-folder, membership toggling, TikTok parser + matcher.
- LB3: smart playlists (`smart.rs`: 12 rule fields, all/any, sort, limit, live preview, 7 templates, injection-safe), queue: save as playlist + recently played tab.

## Phase 4 delivered

- `src-tauri/src/providers/`: `UnifiedTrack`, `Licence` (CC URL parsing; unknown licence =
  no modification), `ProviderInfo`, duplicate detection that never merges remixes, live, slowed,
  different artists or durations more than 2 s apart.
- `providers/jamendo.rs`: official API v3.0 client (tracks, artists, albums, genre tags,
  popularity/newest ordering), 10-minute metadata cache, header error messages, mapping tested
  against the documented response shape.
- DB migration v2: `external_tracks` (metadata + licence only).
- Playback: Jamendo audio streams into a temporary buffer (current + previous file only, wiped
  at start-up) per Jamendo's "cache only to operate, no offline access" term; ND licences play
  locked.
- Commands: `providers_list`, `jamendo_set_client_id` (verified before saving), `search_all`
  (parallel, per-provider errors, paging, dedupe), `search_suggest`, `discover_sections`,
  `providers_remember`.
- UI: universal Search page (Enter in the title bar; suggestions + history), new Discover page
  (Recommended For You from listening time, Recently Discovered, Trending, Recently Added, 8
  genre shelves), Settings → Music sources (provider status, Jamendo client ID), provider and
  licence badges, attribution + link to every Jamendo track (cards, rows, Now Playing).
- Not done: live Jamendo test (needs a client ID); SoundCloud artist profiles/playlist discovery
  (blocked by SoundCloud app approval).

## Phase 3 delivered

- `engine/src/fx.rs`: saturation (ADAA tanh, gain-compensated), tape wow & flutter, chorus /
  flanger / tremolo, vinyl crackle + hiss, grain reverse, glitch stutter, damped delay with
  ping-pong, mid/side width. All buffers pre-allocated; every amount smoothed; neutral on
  Original Audio / licence lock.
- Tape stop (`Controller::tape_stop`, *tape stop on pause* setting): speed and pitch sink together,
  then pause; play spins back up.
- `params.rs`: named effect table `FX` + `Params::set_by_name` — one name→setter mapping used by
  the backend, packs and tests.
- `src/lib/audio-packs.json`: 52 built-in packs (all 27 requested + 25 more TikTok styles),
  shared by the UI and the Rust tests.
- `src/lib/packs.ts`: pack model, intensity 0–150 %, snapshot/match, playlist-linked sounds.
- UI: *Viral Audio* page (categories, search, favourites, my packs, intensity, reset, save as
  my pack, link to playlist, compare original, full effect editor, tape-stop button); playlist
  *Sound* selector; quick pack chips on the Equalizer page and player-bar speed panel.
- Tests: every pack measurably changes the audio (weakest 25 % different from original), effects
  bypass click-free, tape stop behaviour, 2 minutes of extreme settings stay valid and ≤ 0 dBFS;
  pack logic unit tests (requested names present, intensity, reset, match/snapshot).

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

## 0.7.0: better library, recommendations and speed (done)

From a full review of 0.6.0: six-place navigation, new Home, speed slider in the player bar, a
sound per song, A–B loop and clip export, recommendations by tempo/key/energy/skips, merging copies,
Fix my library, quality labels, grouped history, calmer colours and readable text.

## 0.8.0: mixing, smoother glass (built)

Blended and beat-matched hand-overs, best parts only, one tempo for all songs, radio, mixer with
parts and layers, chorus finder, Spotify library check, mini player for games, moderated public
library, new glass design with an orb scene. Interface measured at 4x CPU slowdown without a graphics card: Home and
Now Playing 15 -> 60 frames a second, library scrolling 16 -> 47.

Also for the Mac: one universal app in a .dmg, built, tested and started on a Mac by CI on every pull request.

Next: share packs by code, full-song export, lyrics timing editor, Wrapped share cards.
