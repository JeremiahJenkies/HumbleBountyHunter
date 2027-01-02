# HumbleBountyHunter

*Formerly SONORA.* A premium desktop music player for Windows and Mac: **bit-exact playback at normal speed**, turntable-clean slowed and sped-up playback, pitch-preserving speed control, measured loudness normalisation, synced lyrics, a large local library, Jamendo and SoundCloud discovery, an equaliser, Audio Packs, visualisers and a Gaming Mode.

![Now Playing](docs/now-playing.png)

- **Rust audio engine** (`src-tauri/engine`): Symphonia decoding, a band-limited sinc resampler (rate conversion and varispeed), Signalsmith Stretch time-stretching only while it is needed, BS.1770 loudness, DSP, FFT analysis and WASAPI output through cpal. It has no UI code and its own test suite.
- **Rust app shell** (`src-tauri/src`): Tauri 2, SQLite library, folder scanner, SoundCloud OAuth/API, tray icon, global shortcuts and a mini player window.
- **Interface** (`src`): React, TypeScript, Tailwind, Framer Motion and Lucide icons.

## What's new in 0.5.0

In-app updates (signed, from this repository's releases), tray-only playback that unloads the interface to free memory, a live memory and CPU readout, near-zero CPU while paused, output-device switching that carries on from the exact moment you were hearing, no click when starting mid-song while slowed with the key kept, new installer artwork and visible keyboard focus everywhere. Full notes: [docs/release-notes/0.5.0.md](docs/release-notes/0.5.0.md). Manual test checklist: [docs/TEST_MATRIX.md](docs/TEST_MATRIX.md).

## What's new in 0.4.0

A new name and icon, and a transparent signal path: untouched audio at 1.00x, clean sample-rate conversion, turntable-style slowed playback, loudness measured once per song, synced lyrics, cover-tinted Now Playing, Ctrl+K command palette, sleep timer, media keys with the Windows media overlay, and lighter memory use. Full notes: [docs/release-notes/0.4.0.md](docs/release-notes/0.4.0.md). Audit write-up: [docs/AUDIT_0.4.md](docs/AUDIT_0.4.md).

## What's new in 0.3.0

Viral Audio (82 Audio Packs with real effects), a distortion-free audio engine with true-peak limiting and loudness matching, a parametric EQ with a live graph, Search everywhere and a new Discover page with Jamendo, TikTok Favourites import, watched folders, smart playlists, Wrapped, profiles, Discord Rich Presence, many new themes, Lite mode, and a phone remote with Wi-Fi file sharing. Full notes: [docs/release-notes/0.3.0.md](docs/release-notes/0.3.0.md).

## Install (Mac)

macOS 13 or later; one app for Apple silicon and Intel. Download `HumbleBountyHunter_x.y.z_mac.dmg` from **Releases** and drag the app to Applications. It is signed without an Apple developer account, so macOS blocks it the first time: **System Settings → Privacy & Security → Open Anyway**. ShadowPlay and the WebView2 memory reading are Windows only.

## Install (Windows 11)

1. Open the repository's **Releases** section (or the **Actions** tab → latest **Build installers** run).
2. Download the **HumbleBountyHunter-windows** artifact.
3. Unzip it and run `HumbleBountyHunter_x.y.z_x64-setup.exe` (the per-user installer, no admin rights needed). There is also an `.msi`.

Every build of `main` also publishes both installers to the **Releases** section (tagged with the version in `tauri.conf.json`), together with `latest.json`, the signed update manifest.

**Updates:** from 0.5.0 on the app updates itself (Settings → About, or the **Update** chip in the title bar). Releases are signed with the project's update key; the public key is in `src-tauri/tauri.conf.json` and CI signs with the `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` repository secrets. Anyone on 0.4.0 or older installs 0.5.0 once by hand.

The installer is not code-signed, so Windows SmartScreen may warn you the first time. Click **More info → Run anyway**. If WebView2 is missing, the installer downloads it.

## What it does

| Area | Details |
|---|---|
| Speed | 0.50x – 2.00x. Presets for every value in the spec, plus a slider, a number box, a reset button, keyboard and mouse-wheel control, and global shortcuts. Changes apply live, with no restart and no jump in position. |
| Pitch | Pitch is preserved by default (phase-vocoder time-stretching, not a `playbackRate` change). There is a separate ±12 semitone pitch control and a "vinyl" mode where pitch follows speed. |
| Presets | 16 one-click edit styles based on settings commonly used on TikTok and YouTube: slowed + reverb, late night, clean slowed, super slowed, sped up, nightcore, sped up (same key), daycore, vaporwave, screwed style, 8D audio, bass boosted, underwater, old radio/phone and lo-fi. Several of them are also in the quick speed panel. |
| Effects | 8D auto-panning, low-pass and high-pass filters, 10-band EQ with presets, bass and treble shelves, reverb, pre-amp, loudness normalisation, stereo balance, soft limiter and output-device selection. |
| Smoothness | Rendering happens in 256-sample blocks. Speed and pitch changes glide over about 30 ms, play, pause and seek fade over 12 ms, the next track hands over gaplessly, and a decoder thread keeps about 4 s buffered so the audio thread never touches the disk. |
| Library | Import files or whole folders (recursive, in the background, in batches). Reads tags and embedded or folder artwork, detects duplicates by content fingerprint, lets you edit tags (optionally written back to the file), and cleans up missing files. Search is instant (SQLite FTS5 prefix matching). Lists are virtualised and pages load on demand, so 5,000+ tracks stay fast. |
| Formats | MP3, WAV, FLAC, AAC/M4A, OGG Vorbis, Opus, ALAC and AIFF. |
| Discovery | Recently played, most played, favourites, playlists (mixed local and SoundCloud, sort, reorder, pin), history with the speed each track was played at, and genre and duration filters. |
| SoundCloud | Official API only. Search tracks, artists and playlists, explore by genre, view artwork, creator, duration and plays, and open the original page. See the rules below. |
| Gaming Mode | Hides to the tray, turns off the visualiser and animations, keeps global shortcuts active, and can open an always-on-top mini player. Close-to-tray, start minimised and launch-at-startup are options. |
| Visualiser | Bars, waveform, radial and spectrum modes, bass/mid/treble meters, beat indicator and an interactive waveform seek bar. Analysis only runs while it is visible. |

### Keyboard

| In the app | Action |
|---|---|
| Space | Play / pause |
| ← / → | Seek 5 s (with Shift: previous / next track) |
| ↑ / ↓ | Volume |
| `[` / `]` | Slow down / speed up (steps through the presets) |
| `0` | Back to 1.00x |
| M, S, R, Q | Mute, shuffle, repeat, queue |
| Ctrl+F | Search |

The global shortcuts work even while a game has focus. You can rebind them in Settings → Gaming & shortcuts. The defaults are: Ctrl+Alt+Space play/pause, Ctrl+Alt+→/← next/previous, Ctrl+Alt+↑/↓ volume, Ctrl+Alt+M mute, Ctrl+Alt+] / [ speed up/down, Ctrl+Alt+0 normal speed, Ctrl+Alt+G Gaming Mode.

## SoundCloud setup

SoundCloud requires every client to use its own registered app.

1. Register an app at <https://soundcloud.com/you/apps>.
2. Set its redirect URI to `http://127.0.0.1:8746/callback`.
3. In SONORA, go to **Settings → SoundCloud** and paste the client ID and secret. They are stored in **Windows Credential Manager**, never in the database or in the UI bundle.
4. Optionally click **Connect SoundCloud** to sign in (OAuth 2.1 Authorization Code with PKCE S256, through your browser). Search and public playback work without signing in, using the Client Credentials grant.

### How SoundCloud playback works

I looked into whether SoundCloud tracks can go through SONORA's engine. Technically they can: the documented `/tracks/{urn}/streams` endpoint gives a stream that SONORA decodes like any file. The API Terms of Use, however, forbid modifying User Content unless the uploader has expressly consented, for example by choosing a Creative Commons licence. So SONORA handles it like this:

- **CC BY, BY-SA, BY-NC, BY-NC-SA and CC0** allow adaptations. Speed, pitch and effects all work, and the track is labelled **Speed OK**.
- **All rights reserved** and **No-derivatives** licences play exactly as published at **1.00x**, with effects bypassed. The track is labelled **1.00x only**, and the speed control shows why.
- **Preview-only** tracks play their 30-second preview and are labelled as previews. **Blocked or region-restricted** tracks are shown as unavailable and are never bypassed.
- Every SoundCloud track shows its uploader and links back to SoundCloud. Tokens are cached and refreshed; refresh tokens are single-use and are rotated straight away.

Most mainstream uploads are "all rights reserved", so on SoundCloud the speed feature mainly works with Creative Commons music. Your local library has no such restriction.

## NVIDIA ShadowPlay / Instant Replay

SONORA plays through the normal Windows mixer (WASAPI shared mode). The processed audio (speed, pitch and EQ) is therefore part of system audio, the same way a browser's audio is.

1. In the NVIDIA app (or GeForce Experience), go to **Settings → Capture → Audio** and enable system audio capture.
2. Make sure SONORA's output device (Settings → Audio) is the device being recorded. That is your default device unless you changed it.
3. If clips are missing music, check that SONORA isn't muted in the Windows volume mixer and that the game and SONORA use the same output device.

SONORA never hooks into or changes recorders.

**Not tested yet:** ShadowPlay capture has not been tested, because it needs an NVIDIA GPU on Windows. The behaviour above follows from SONORA using ordinary shared-mode output. Please confirm it with a quick Instant Replay clip.

## Development

Requirements: Node 22, Rust stable, and on Windows the MSVC build tools plus LLVM (for `bindgen`; set `LIBCLANG_PATH`). On Linux you also need the Tauri system packages.

```bash
npm install
npm run tauri dev          # run with hot reload
npm run tauri build        # build installers (on Windows: NSIS .exe + .msi)

npm test                                     # interface unit tests
cd src-tauri
cargo test --release -p sonora-engine        # audio engine tests
cargo test --release -p sonora --lib         # database, scanner, SoundCloud, shortcuts tests
python3 ../scripts/make_starter.py           # regenerate the starter collection (needs numpy, Pillow, ffmpeg)
```

### Layout

```
src-tauri/engine/   audio engine crate (no UI dependencies)
  source.rs         Symphonia decode -> interleaved stereo, seeking, waveform overview
  decoder.rs        background decode thread, ~4 s queue, gapless next-track hand-over
  renderer.rs       real-time path: stretch, DSP, fades, playhead, end-of-track
  dsp.rs            biquads, Freeverb, smoothing, soft limiter
  analysis.rs       FFT bands, waveform, bass/mid/treble, beat detection
  output.rs         cpal/WASAPI output, device list and switching
src-tauri/src/      Tauri app: commands, SQLite (db.rs), scanner (library.rs),
                    SoundCloud (soundcloud.rs), tray, global shortcuts
src/                React UI (pages/, components/, store/)
scripts/            starter-collection synthesiser
```

### Starter collection

The installer includes four short original tracks: *Glass Horizon*, *Low Orbit*, *Night Circuit* and *Tidewater*. `scripts/make_starter.py` synthesised them from oscillators and noise, with no samples or third-party audio, and they are dedicated to the public domain under CC0. They are imported automatically on first launch.

## Development checklist

| Phase | Status |
|---|---|
| 1. Architecture & project setup | ✅ Done |
| 2. Audio engine | ✅ Done. Decoding, rendering and output; tested |
| 3. Real-time speed & pitch preservation | ✅ Done. All 18 presets tested for duration and pitch |
| 4. Local library | ✅ Done. Scanner tested on every supported format |
| 5. SQLite database | ✅ Done. Migrations, FTS search and a 5,000-track performance test |
| 6. SoundCloud integration | ✅ Implemented. PKCE, the redirect and the licence rules are unit-tested. Live API calls need your credentials (see below) |
| 7. Interface | ✅ Done. Checked by running the real app (Linux build) and taking screenshots |
| 8. Gaming Mode & global shortcuts | ✅ Implemented. Binding parsing tested; still needs a hands-on check on Windows |
| 9. ShadowPlay compatibility | ⚠️ Not tested (needs NVIDIA hardware). Setup steps above |
| 10. Performance | ✅ Done. Analysis pauses when hidden or in Gaming Mode, status updates drop to 5 Hz when idle, the scanner commits in batches, and lists are virtualised |
| 11. Automated tests | ✅ Done. 16 engine tests, 12 backend tests and 4 UI tests |
| 12. Windows installer | ✅ GitHub Actions builds NSIS and MSI installers on `windows-latest` and runs every test on Windows first |

### Tested so far

- **Engine tests** (Linux; CI repeats them on Windows): every speed preset keeps 440 Hz within 1% and gives the right duration, including 44.1 → 48 kHz conversion. Also covered:
  - pitch shift and vinyl mode
  - live speed changes with no clicks and no playhead jump
  - seeking, and click-free pause/resume
  - SoundCloud locked mode
  - decoding of all six container formats
  - gapless hand-over
  - a 10-minute session with parameter changes
  - EQ and limiter bounds
- **Backend tests:** migrations, search, filters and sorting, playlists, favourites, history, SoundCloud records, a 5,000-track query speed test, the folder scanner (all formats, duplicates, unchanged-file skip), the PKCE RFC 7636 test vector, the loopback redirect including a state mismatch, licence and availability rules, and the shortcut defaults.
- **UI:** the real app ran on a virtual display. Home, Library, Now Playing, Equalizer, SoundCloud and the mini player were exercised with clicks and checked by screenshot. The starter collection imported and played.

### Still to do on your Windows PC

- Install from the CI artifact and play a few tracks while changing speed.
- Try the global shortcuts while a game has focus.
- Record an Instant Replay clip to confirm ShadowPlay picks up the music.
- If you use SoundCloud, add your app credentials and try a search and a Creative Commons track.
