# HumbleBountyHunter — development directive

HumbleBountyHunter (renamed from SONORA in 0.4.0; internal crate names, the app identifier
`app.sonora.player` and data paths keep the old name on purpose so libraries carry over) is a
Windows desktop music player: Rust audio engine (`src-tauri/engine`), Tauri 2 backend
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

## Design

Premium glassmorphism: deep navy/charcoal backgrounds, purple–cyan–teal gradients, translucent
panels, subtle borders, smooth subtle motion. Match existing pages (`.glass`, `.chip`, `.btn`,
`section-title`, `grad-text`).

## Checks before reporting

- `npx tsc -b` and `npm test` for UI changes.
- `cargo test --release` in `src-tauri/engine` for engine changes.
- `cargo check --lib` in `src-tauri` for backend changes.

## Report format

Requested features done · extra improvements made · bugs found and fixed · tests run (and which
were not) · what needs credentials or licensing approval · what is next.
