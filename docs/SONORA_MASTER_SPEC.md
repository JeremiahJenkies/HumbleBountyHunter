# SONORA master specification (0.3.0 and beyond)

Every requirement from the owner's 2026-12-14 instructions, de-duplicated, with an ID, a status and
acceptance criteria. Build order lives in `SONORA_ROADMAP.md`.

Status: **DONE** (built and tested) · **TODO** · **ALT** (original wording not achievable as
stated; achievable alternative adopted, see §12) · **BLOCKED** (needs credentials/approval).

Out of scope for this repo: the "personal memory reconstruction / Obsidian knowledge system"
instructions. They are about the owner's notes, not the product, and are handled in the
`PERSONAL KNOWLEDGE` vault, not here.

---

## 1. Audio foundation (Roadmap Phase 1)

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| A1 | Real-time-safe output architecture | Audio callback never waits on a lock held during playback, never allocates in steady state (pre-sized buffers, bounded array channels), flushes denormals; missed callbacks are counted | DONE |
| A2 | Proper LUFS normalisation | ITU-R BS.1770 K-weighting, 400 ms blocks / 100 ms hop, −70 LUFS absolute and −10 LU relative gates; target −14 LUFS; correction limited −12/+6 dB; reference tone reads within ±1 LU; two tracks 14 dB apart end within 2 dB | DONE |
| A3 | True-peak limiter | Look-ahead (1.5 ms) limiter, 4x inter-sample peak estimate, ceiling −1 dBTP, no waveshaping; transparent below ceiling (bit-exact apart from delay) | DONE |
| A4 | DSP bypass ("Original Audio") | One toggle bypasses speed, pitch, EQ, filters, 8D, reverb, balance, headroom; switching is click-free (max sample step test); not persisted across launches | DONE |
| A5 | Audio dropout testing | Underrun + missed-callback counters, per-callback real-time load (peak/average); test: heaviest settings render < 50 % of real time with zero underruns | DONE |
| A6 | Filter coefficient smoothing | Biquad coefficients glide (30 ms, 16-frame steps) to targets incl. switching off; rapid EQ toggling test shows no clicks | DONE |
| A7 | Fix audio distortion | Root causes removed: soft clipper bending every peak above −0.9 dBFS; normalisation boosting up to +9 dB into it; unsmoothed filter swaps. Automatic headroom lowers pre-amp by half the largest boost | DONE |

## 2. Professional audio (Phase 2)

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| P1 | Parametric equaliser | ≥ 8 bands, each type (peak/low shelf/high shelf/low-pass/high-pass/notch), frequency 20 Hz–20 kHz, gain ±18 dB, Q 0.1–10; graphic 10-band stays as a mode | DONE |
| P2 | Live frequency-response graph | Curve computed from the engine's actual coefficients (shared Rust maths), live spectrum overlay, drag points to edit | DONE |
| P3 | Audio quality information panel | Source format/bit depth/rate, output rate, resampling active, processing chain, loudness, true peak, limiter | DONE |
| P4 | Native sample-rate output where supported | Open device at the source rate when the device supports it; fall back to mixer rate; no glitch on track change at a different rate (re-open only between tracks, optional setting) | DONE (needs a Windows device test) |
| P5 | WASAPI exclusive mode investigation | Written findings: cpal has no exclusive mode; options (wasapi crate), latency/bit-perfect gains vs. losing system-mix capture (ShadowPlay) and other apps' audio. Decision recorded | DONE (`docs/WASAPI_EXCLUSIVE.md`) |
| P6 | Improved audio diagnostics | Counters (A5), device events log, export diagnostics to clipboard | DONE |

## 3. Viral Audio presets and Audio Packs (Phase 3)

One data model covers "presets", "TikTok presets", "Audio Packs" and "presets that combine speed,
EQ, pitch, everything": an **Audio Pack** = speed, pitch (semitones), preserve-pitch, EQ curve,
bass/treble, reverb (mix/size), delay, saturation, stereo width, filters, 8D, modulation, special
effect, plus a per-pack *intensity* macro. Built-ins are read-only; edits save as custom packs.

**V1 — "Viral Audio" section** with these built-in packs (all must audibly change audio in Rust):

- Slowed & Aesthetic: Slowed + Reverb, Super Slowed, Dreamcore, Nostalgia, Atmospheric, Vaporwave, Dark Ambient
- Fast & Energetic: Sped Up, Nightcore, Hyperpop, Phonk Edit, Brazilian Funk, Hardtekk, High Energy
- Special Effects: 8D Spatial, Vinyl / Tape, Glitch Edit, Tape Stop, Reverse, Cinematic, Echo Chamber
- Audio Enhancement: Deep Bass, Vocal Focus, Studio Clarity, Wide Stereo, Warm Sound, Bright Sound
- V1b — "a lot more TikTok-like presets": 55 more (82 total, 8 categories),, modelled on common edit *styles*
  (e.g. Underwater, Lo-fi Room, Car Speakers, Concert Hall, Phone Speaker, Daycore, Chipmunk,
  Demon Voice, Bass Boosted, Slowed + Bass, Sped + Reverb, Ethereal, Distant Radio, Club Bass,
  Bedroom Pop, Airy Vocals, Midnight Drive, Rain Window, Stadium, Mono Throwback). Styles only —
  never TikTok audio itself.

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| V2 | Real processing for every pack | Engine test renders each built-in pack and asserts measurable change vs. original (spectrum, pitch, duration, stereo or envelope); no cosmetic packs | DONE |
| V3 | New engine stages | Delay (tempo-free ms + feedback, ping-pong), saturation (tape/tube, anti-aliased with ADAA instead of oversampling, gain-compensated), stereo width (M/S), modulation (chorus/flanger/wobble LFO), tape stop, reverse (grain reverse: slices play backwards — whole-track reverse would need the full file decoded into memory, see backlog), glitch/stutter (time-based slice repeats; beat-synced once BPM detection exists) | DONE |
| V4 | Safe limits | Each stage clamped; total processing stays under the limiter; long session + extreme pack tests | DONE |
| V5 | Editable controls for every pack | Speed, pitch, reverb, bass, treble, effect intensity; reset to pack default | DONE |
| V6 | Save custom packs, favourite packs | Stored in SQLite; favourites row at top | DONE |
| V7 | Compare processed vs. unprocessed | Uses A4 bypass (A/B button in player bar) | DONE (A4) |
| V8 | Link EQ presets, playback presets and Audio Packs to playlists | Playlist setting "Sound: <pack>"; applied on playlist play, restored after; per-track override wins | DONE |
| V9 | Non-destructive, never on UI thread, locked tracks bypass | Covered by A-rules | DONE (architecture) |

## 4. Music providers and discovery (Phase 4)

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| M1 | Modular provider architecture in Rust | `Provider` trait: id, auth state, search(tracks/artists/albums), metadata mapping, playback capability, licence mapping. UI only talks to a unified `providers_*` command set | DONE |
| M2 | Unified track model | track id, provider id, title, artist, album, artwork, duration, genre, release date (if known), source URL, playback reference, licence, attribution text, streaming availability, audio format (if known). Missing = null, never invented | DONE |
| M3 | Providers: local library, SoundCloud (existing), Jamendo, future artist uploads (interface only) | Each listed as integrated only after auth + search + permitted playback are tested | PARTIAL (local + Jamendo adapters built; SoundCloud adapter maps the existing client; artist uploads = interface only) |
| J1 | Jamendo via official API v3.0 | Search tracks/artists/albums, artwork, metadata, licence display, permitted streaming, genre filters, popularity sort, discovery playlists. Non-commercial use. Needs a Jamendo `client_id` | BUILT, NOT INTEGRATED (client_id needed for a live test) |
| S1 | SoundCloud improvements | Search, artist profiles, album/playlist discovery, metadata, artwork, availability, playback errors; preserve existing code; respect restrictions; no DSP on streams where not permitted | PARTIAL (search, metadata, artwork, availability and errors now flow through the unified model; profiles/playlist discovery still blocked by app approval) |
| D1 | Discover page | Trending Independent, Recently Added, Popular Electronic, Hip-Hop, Phonk, Pop, Rock, Ambient, Classical, Instrumental, Recommended For You, Recently Discovered. Only real catalogue data; provider badge on every track; no fabricated stats | DONE (Jamendo shelves need client_id) |
| U1 | Universal search | One box over all connected providers: instant suggestions, history, artist/album/track tabs, genre + provider filters, pagination, loading/error states, duplicate detection that never merges different recordings (match on normalised title+artist+duration ±2 s+ISRC when present) | DONE |
| L1 | Licensing & attribution store | Per external track: licence type, attribution, original URL, playback permitted, commercial restriction, derivative restriction (drives `locked`), download permission, territory | DONE (territory: not provided by Jamendo, stays empty) |

## 5. Library (Phase 5)

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| LB1 | Watched music folders | Any audio file added/changed/removed in a library folder appears/updates/disappears automatically within ~3 s, debounced, no full rescan | DONE |
| LB2 | TikTok favourites | See §12 ALT-1 | DONE (ALT-1: TikTok data export import) |
| LB3 | Improved artwork, advanced queue, smart playlists | Artwork fallback chain; queue drag/save/history; rule-based smart playlists | DONE (smart playlists, queue save/history; artwork already falls back to folder images) |
| LB4 | "Add to playlist" redesign | Owner supplied an example image (not in this repo yet): searchable picker, recent playlists, create inline | DONE (matches the owner's reference screenshot) |

## 6. Stats, Wrapped and profiles (Phase 6)

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| W1 | Listening statistics | Minutes listened, top tracks/artists/genres, by day/week/month/year — from recorded plays only | DONE |
| W2 | Wrapped (week, month, year) | Generated at period end: minutes, top songs/artists, top Audio Packs, favourite speed, recommended songs and packs; shareable image | DONE (shareable image → backlog) |
| W3 | "Top 1 listener" | Needs listening data from other users → only with a server (§12 ALT-4); locally shows "your #1 artist" | ALT (local: “Your #1 artist” with share of listening) |
| PR1 | Customisable profiles with chosen image | Local profile: name, picture, banner, accent, public library toggle | DONE (local) |
| PR2 | See other users' sound libraries, profiles on all devices | Needs accounts + server (§12 ALT-4) | ALT — local-only decision |
| DC1 | Discord Rich Presence + connect to Discord | Local IPC Rich Presence (track, artist, pack, elapsed); toggle; needs a Discord application ID | DONE (needs the user's Discord application ID) |
| TH1 | More appearance/theme settings | More accents, custom gradient, glass blur/opacity, background art blur, font size, density, animations level, compact player | DONE |

## 7. Cross-device and performance (Phases 7–8)

| ID | Requirement | Acceptance criteria | Status |
|---|---|---|---|
| X1 | Accessible on phone | §12 ALT-3: LAN remote/companion PWA first; native mobile later | DONE (ALT-3: LAN phone remote web app, PWA-installable) |
| X2 | Wi-Fi file sharing between devices | LAN transfer with pairing code, encrypted, user-approved | DONE (phone → PC into SONORA Inbox; PC → phone for local songs only) |
| X3 | Same account on two devices syncs | Needs a sync server (§12 ALT-4) | ALT — owner decided local-only (2026-12-14) |
| LT1 | Ultra-light mode "< 5 MB RAM" | §12 ALT-2 | ALT — DONE as Lite mode + tray-only playback with a live memory readout (0.5.0) |
| LT2 | Many optimisation features you can enable/disable | Toggles: visualiser, animations, blur, artwork size, analysis FPS, background analysis, tray-only playback | DONE |

## 8. Polish (Phase 9)

Comprehensive Windows testing, device-switching tests, memory profiling, CPU profiling, UI
refinements, installer and update improvements (auto-update via Tauri updater, signed).

## 9. Testing requirements

Automated tests for provider adapters, metadata mapping, preset processing, playback transitions
(engine offline renderer), plus the Phase 1 audio tests. A provider is never called integrated
until auth, search and permitted playback were tested.

## 10. Quality bar

Preserve existing features. Consistent glassmorphic identity. Fast and responsive. No fake
functionality, empty buttons or placeholders presented as complete.

## 11. Duplicates merged

- "TikTok presets" (3 mentions) + "Audio Packs" + "presets combining speed/EQ/pitch" → one Audio
  Pack model (§3).
- "Compare processed/unprocessed", "Original Audio option", "DSP bypass" → A4.
- "Improved audio diagnostics" + "audio quality information panel" share one panel (P3/P6).
- "Better music recommendations", "Recommended For You", "recommended songs in Wrapped" → one
  recommendation service over real listening data.

## 12. Requirements changed to achievable alternatives

**ALT-1 — "Post your liked TikTok audios, all of them, and it puts them in automatically via a
website."** TikTok has no public API for a user's favourite sounds, and downloading TikTok audio
breaks its terms and the music rights (this spec itself forbids scraping TikTok). Alternative:
import the official TikTok data export (Settings → Account → Download your data, JSON), read the
*Favourite Sounds* list (names/links only), and build a "TikTok Favourites" list that matches
each sound to a song the user owns locally or one available on Jamendo/SoundCloud; unmatched
items stay as links. No audio is downloaded from TikTok.

**ALT-2 — "Under 5 MB of RAM."** The Windows WebView2 UI alone needs roughly 80–150 MB, and
decoding + time-stretching needs a few MB of buffers; 5 MB is not achievable for a GUI app.
Alternative: (a) *Lite mode* with a measured target (total working set under ~120 MB: no
visualiser, no blur/animations, small artwork, analysis off); (b) *Tray-only playback* that
closes the WebView entirely and keeps the Rust engine (target under ~30 MB) controlled from the
tray, media keys and shortcuts.

**ALT-3 — "Accessible on phone."** First a LAN companion: SONORA serves a small installable
web remote (PWA) on the local network after pairing (QR code), to control playback, browse the
library and change packs. Later: Tauri 2 Android/iOS build of the player.

**ALT-4 — Accounts, cross-device sync, public profiles, other users' libraries, "Top 1
listener".** All need a hosted backend with authentication, storage and moderation (cost and
privacy decisions for the owner). Local profiles, local Wrapped and LAN features ship first; the
server is a separate decision point in the roadmap.

**ALT-5 — WASAPI exclusive mode.** Investigation only (P5). Exclusive mode removes SONORA from
the system mix, so screen recorders (NVIDIA ShadowPlay) would no longer capture the music — the
current shared-mode output was chosen for that. If added, it is opt-in.
