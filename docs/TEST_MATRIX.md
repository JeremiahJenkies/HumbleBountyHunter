# Windows test matrix

What the automated tests cover, and the manual checks to run on real Windows PCs before a
release. Tick a row when it has been run on that setup; note the build number.

## Automated (every CI run, on Windows)

| Area | Tests |
|---|---|
| Audio engine (`cargo test --release -p sonora-engine`) | bit-exact 1.00x path, resampler, varispeed, stretch in/out without clicks, every speed preset, pitch shift, seek, pause/resume fades, gapless hand-over, long sessions, effects bounds, true-peak limiter, loudness (BS.1770), locked tracks, Original Audio, **device switching**: exact-sample continuity across 48 → 44.1 kHz, speed/pitch/pause across a 96 kHz device and a reconnect, tape stop during a switch, mid-song starts on the stretcher |
| Backend (`cargo test --release -p sonora --lib`) | database and migrations, scanner, watcher, smart playlists, SoundCloud, shortcuts, lyrics, loudness store, backups, phone remote input checks, tray-only queue rules, process-tree memory measure |
| Interface (`npm test`, `npx tsc -b`) | stores, lyrics timing, release-note text, type-check |
| Updates | CI signs the installer for its version and refuses to publish if the signature is not bound to it (`scripts/latest-json.mjs`) |

## Manual (real hardware)

Setups: **A** Windows 11 desktop, Realtek onboard + USB DAC · **B** Windows 11 laptop, Bluetooth
headphones · **C** Windows 10 22H2, HDMI monitor audio · **D** low-end PC (4 GB RAM, iGPU).

| # | Check | A | B | C | D |
|---|---|---|---|---|---|
| 1 | Fresh install (per-user, no admin); installer shows the neon sidebar/header; WebView2 bootstrap on a PC without it | | | | |
| 2 | Upgrade from SONORA 0.3.x and HumbleBountyHunter 0.4.0: library, playlists, history, packs, profile, settings and "start with Windows" kept | | | | |
| 3 | In-app update 0.5.0 → next release: chip appears, notes shown, install and restart, still on the same song paused | | | | |
| 4 | Switch output device mid-song in Settings → Audio (each device): carries on from the same moment, no click; Settings shows the new rate | | | | |
| 5 | Unplug USB DAC / turn off Bluetooth mid-song: falls back to the default device and keeps going; plug back in and pick it again | | | | |
| 6 | Same checks at 0.80x slowed (pitch kept) and 1.25x nightcore (pitch follows speed) | | | | |
| 7 | 44.1 / 48 / 96 / 192 kHz files with "match source rate" on: device switches rate on track change only | | | | |
| 8 | Tray-only playback: close the window with the option on; music continues through the queue; next/previous/play-pause from the tray, media keys, Windows media overlay and shortcuts; reopen resumes the same track without a gap | | | | |
| 9 | Settings → Performance memory readout: note app + interface MB playing, idle, and after tray unload (target: interface drops by most of its memory) | | | | |
| 10 | CPU while paused (Task Manager): close to 0 % with the window open | | | | |
| 11 | Gaming Mode with a full-screen game: no stutter in audio or game; global shortcuts work | | | | |
| 12 | Sleep / hibernate mid-song and resume: device reopens, position kept | | | | |
| 13 | 150 % and 200 % display scaling: interface sharp, installer readable | | | | |
| 14 | Keyboard only: tab through every page, focus ring always visible, Ctrl+K palette | | | | |
| 15 | Phone remote over Wi-Fi (Windows Firewall prompt), pairing, send a song | | | | |
| 16 | Large library (20 000+ songs): scan time, scrolling, search, background loudness analysis | | | | |
