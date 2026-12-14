# WASAPI exclusive mode — investigation (spec P5)

Date: 2026-12-14 · Status: **investigated, not implemented (opt-in candidate for later)**

## Where SONORA is today

SONORA outputs through `cpal`, whose Windows backend opens WASAPI in **shared mode**. The engine
renders 32-bit float stereo at the device's mix rate (or the file's own rate when
*Match source sample rate* is on and the device accepts it) and Windows' audio engine mixes it
with every other app.

Shared mode was chosen on purpose: SONORA's processed audio is part of the normal system mix, so
NVIDIA ShadowPlay / the NVIDIA app, OBS desktop capture and Discord screen-share pick it up.

## What exclusive mode would give

- Bit-perfect playback with Original Audio on: no Windows mixer, no system volume stage, no
  system-side resampling.
- Lower and more predictable latency (smaller, fixed device buffers).

## What it costs

- **Recording/streaming tools stop capturing SONORA**: they record the shared mix (loopback), which
  exclusive streams bypass. This breaks the reason shared mode was chosen.
- Every other app on that device goes silent while SONORA holds it (games, Discord, browser).
- The device must accept the exact format (rate, bit depth, channel count). Many USB/Bluetooth
  devices only accept a few; each track at a different rate needs a reopen (a short gap).
- Not available through `cpal`: it needs the `wasapi` crate (supports exclusive, event-driven
  mode) as a second output backend, plus format negotiation (float → 24/16-bit integer with
  dither), period alignment and device-loss handling.
- Most of SONORA's value is processing (speed, pitch, effects); bit-perfect only applies when
  everything is bypassed.

## Decision

Not in 0.3.0. If added later it will be an **opt-in "Exclusive (bit-perfect)" output** in
Settings → Audio with a clear warning that recorders and other apps lose the device, falling
back to shared mode automatically when the device refuses the format. Tracked in
`FEATURE_BACKLOG.md`.

Effort estimate: medium-large (new output backend + format negotiation + tests on real devices).
