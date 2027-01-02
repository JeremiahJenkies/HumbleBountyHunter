# HumbleBountyHunter — development directive

HumbleBountyHunter (renamed from SONORA in 0.4.0; internal crate names, the app identifier
`app.sonora.player` and data paths keep the old name on purpose so libraries carry over) is a
Windows and macOS desktop music player: Rust audio engine (`src-tauri/engine`), Tauri 2 backend
(`src-tauri/src`), React + TypeScript + Tailwind UI (`src`), SQLite library. Releases are built by
`.github/workflows/build.yml` and published to GitHub Releases of the public repo
JeremiahJenkies/HumbleBountyHunter, with a signed `latest.json` for the in-app updater (the
private signing key lives only in the repo secrets; never commit it).

The full product specification is `docs/SONORA_MASTER_SPEC.md`; build order is
`docs/SONORA_ROADMAP.md`; extra ideas are `docs/FEATURE_BACKLOG.md`. Read the roadmap to see which
phase is current before starting work.

## How to work

- Build in roadmap order. Finish, test and report a phase before starting the next.
- Inspect only the files a task touches. Reuse existing components, stores and styles.
- Prefer the smallest change that fully works. No placeholder buttons, fake data or features
  presented as finished when they are not.
- Proactively implement small, safe, reversible improvements that fit the current phase, and list
  them in the report. Larger ideas go in `docs/FEATURE_BACKLOG.md`.
- Never claim something is tested, integrated or working unless it was actually run.

## Audio rules (non-negotiable)

- All audio processing happens in Rust on the audio/decoder threads. Never in React.
- The audio callback must not block, allocate in steady state, lock contended mutexes, or touch
  disk/network. Communicate with lock-free atomics (`params.rs`) and bounded channels.
- Every parameter change is smoothed (`Smooth`, biquad coefficient glide). No clicks.
- Signal path: source → sinc resampler (`resample.rs`: rate conversion + varispeed) → direct copy
  or Signalsmith Stretch. Neutral speed/pitch must never run through the stretcher (bit-exact at
  the device rate); sample-rate conversion must never be done by the stretcher. Pitch-follows-speed
  and tape stop are varispeed. Keep `PathKind` reporting accurate.
- Normalisation uses measured loudness (`track_loudness`, BS.1770) as one static gain per track or
  album; the adaptive meter is only the fallback for unmeasured tracks.
- Output passes the true-peak limiter (−1 dBTP). Never re-introduce a waveshaping clipper.
- Processing is non-destructive: source files are never modified; "Original Audio" (`bypass`)
  must always return the untouched sound instantly.
- Licence-locked tracks (`locked`) get no speed/pitch/effects.
- Engine changes need a test in `src-tauri/engine/tests/engine.rs` (offline renderer).
  Run: `cd src-tauri/engine && cargo test --release`.

## Licensing rules (non-negotiable)

- Never scrape or download from Spotify, YouTube, TikTok or any platform without an official API
  that permits it. Never bypass DRM, disabled downloads or preview limits.
- Store licence, attribution, source URL and permissions for every external track. Never invent
  metadata or statistics.
- Jamendo: official API only, non-commercial use, respect each track's Creative Commons licence;
  no caching/redistribution unless the licence and API terms allow it.
- SoundCloud: respect API approval, streaming and storage restrictions.

- Spotify: official Web API and Web Playback SDK only. Never process, record, download or mix its
  audio with other sources; always credit it with a link back.
- Downloads only from sources that permit them (`downloads.rs`); keep refusing streaming sites.
- "Fix my library" (`fixer.rs`) asks MusicBrainz and the Cover Art Archive: at most one request a
  second, only when the listener presses the button, and nothing is saved without showing it first.

## Design

Premium glassmorphism: deep navy/charcoal backgrounds, purple–cyan–teal gradients, translucent
panels, subtle borders, smooth subtle motion. Match existing pages (`.glass`, `.chip`, `.btn`,
`section-title`, `grad-text`).

To make a theme or loading animation, follow `docs/THEMES.md`. Inject theme CSS only through
`setSheet` (the security policy blocks `<style>` tags).

Navigation is six places with tabs (`src/lib/hubs.ts`). New pages become a tab, not a sidebar item,
and stay hidden until they have something to show. Text is never fainter than `text-white/60`.
Floating panels inside the player bar use `.popover` (blur doesn't work inside a blurred parent).

Look: three `.app-sheet`s (sidebar, page, player bar) with `.glass` panes on them. Live blur
(`backdrop-filter`, `filter: blur`) only on things that float (`.glass-strong`): a blur behind moving
content costs frames everywhere. The orb scene (`components/Scene.tsx`) is drawn
once, sharp for the window and blurred for the sheets, which show the blurred copy at the same spot
through a fixed background; `lib/veil.ts` picks how dark the frost must be for 65% white text to keep
4.5:1. Don't put text straight on the scene. Light from covers goes through `components/Glow.tsx`, blurred once.
Anything that follows the playhead uses `usePlayhead` and writes to the page directly; never
re-render components for it, and select only what you need from `usePlayer`.

## Mac

Mac-only window settings: `src-tauri/tauri.macos.conf.json` (it replaces the whole `windows` list, so
repeat changes there). Interface differences go through `src/lib/platform.ts` (wording, shortcuts,
dragging). WebKit has no canvas `filter`: blur with `drawBlurred` (`src/lib/blur.ts`).

## Blending and mixes

- `engine/src/blend.rs` plans an overlap (`plan`) and plays the incoming song into the ending one on
  the decoder thread (`Incoming`). The audio thread knows nothing about it.
- `src-tauri/src/mixing.rs`: `arm` queues the next song at once and adds the blend when it is
  planned. Interface and tray playback both use it.
- `engine/src/mixdown.rs` draws mixes offline; `src/lib/mix.ts` decides where every part goes.
- Public library: `src-tauri/src/community.rs`, `.github/workflows/community.yml`,
  `scripts/community_add.py`. Only own or freely licensed songs; the owner approves each one. Never
  add a way to share other people's music without that check.

## Sound memory

Every song keeps the sound it was given (`src/lib/songSound.ts`, and `song_sound` in
`headless.rs` for tray playback). Sound changes the app makes itself go through `quietly()`, or they
would be remembered as the listener's choice. Recommendations: `recommend.rs` (backend),
`engine/src/features.rs` (tempo, key, energy, treble limit).

## Memory

Keep the tray at about 15 MB and the engine under 4 MB while playing. No always-on buffers for
optional features, no unbounded caches, no polling while hidden. Measure with the benchmarks above
before and after (`docs/SONORA_ROADMAP.md`, 0.6.0).

## Checks before reporting

- `npx tsc -b` and `npm test` for UI changes.
- `cargo test --release` in `src-tauri/engine` for engine changes.
- `cargo check --lib` in `src-tauri` for backend changes.

## Report format

Requested features done · extra improvements made · bugs found and fixed · tests run (and which
were not) · what needs credentials or licensing approval · what is next.
