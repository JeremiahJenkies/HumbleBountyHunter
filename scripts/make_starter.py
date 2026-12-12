#!/usr/bin/env python3
"""Synthesise SONORA's starter collection: four short original tracks (CC0).

Everything is generated from oscillators and noise here — no samples, no third-party audio.
Requires numpy, Pillow and ffmpeg (with libmp3lame). Writes MP3s with ID3 tags and cover art to
src-tauri/resources/starter/.
"""
import io
import os
import subprocess
import tempfile
import wave

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

SR = 44100
OUT = os.path.join(os.path.dirname(__file__), "..", "src-tauri", "resources", "starter")
rng = np.random.default_rng(7)

NOTES = {"C": 0, "C#": 1, "D": 2, "D#": 3, "E": 4, "F": 5, "F#": 6, "G": 7, "G#": 8, "A": 9, "A#": 10, "B": 11}


def hz(name, octave):
    return 440.0 * 2 ** ((NOTES[name] + 12 * (octave - 4) - 9) / 12)


def env(n, a=0.01, d=0.1, s=0.6, r=0.2):
    t = np.arange(n) / SR
    total = n / SR
    e = np.where(t < a, t / max(a, 1e-4), np.where(t < a + d, 1 - (1 - s) * (t - a) / max(d, 1e-4), s))
    rel = np.clip((total - t) / max(r, 1e-4), 0, 1)
    return e * rel


def osc(freq, n, kind="saw", detune=0.0, phase=0.0):
    t = np.arange(n) / SR
    f = freq * (1 + detune)
    ph = (f * t + phase) % 1.0
    if kind == "sine":
        return np.sin(2 * np.pi * ph)
    if kind == "tri":
        return 2 * np.abs(2 * ph - 1) - 1
    if kind == "square":
        return np.where(ph < 0.5, 1.0, -1.0)
    # band-limited-ish saw: sum of harmonics below Nyquist
    out = np.zeros(n)
    k = 1
    while f * k < SR / 2.2 and k < 40:
        out += np.sin(2 * np.pi * k * f * t + phase) / k
        k += 1
    return out * 0.6


def lowpass(x, cutoff):
    a = np.exp(-2 * np.pi * cutoff / SR)
    y = np.zeros_like(x)
    acc = 0.0
    # vectorised one-pole via cumulative approach in blocks
    for i in range(len(x)):
        acc = (1 - a) * x[i] + a * acc
        y[i] = acc
    return y


def lp_fast(x, cutoff):
    # Simple FFT brick + soft roll-off; fast and good enough for pads/basses.
    X = np.fft.rfft(x)
    f = np.fft.rfftfreq(len(x), 1 / SR)
    X *= 1 / np.sqrt(1 + (f / cutoff) ** 4)
    return np.fft.irfft(X, len(x))


def kick(n):
    t = np.arange(n) / SR
    f = 45 + 110 * np.exp(-t * 30)
    ph = np.cumsum(f) / SR
    return np.sin(2 * np.pi * ph) * np.exp(-t * 7) * 0.9


def snare(n):
    t = np.arange(n) / SR
    noise = rng.standard_normal(n) * np.exp(-t * 18)
    tone = np.sin(2 * np.pi * 190 * t) * np.exp(-t * 25)
    return (lp_fast(noise, 7000) * 0.5 + tone * 0.4)


def hat(n, open_=False):
    t = np.arange(n) / SR
    noise = rng.standard_normal(n)
    X = np.fft.rfft(noise)
    f = np.fft.rfftfreq(n, 1 / SR)
    X *= (f > 6000)
    return np.fft.irfft(X, n) * np.exp(-t * (8 if open_ else 45)) * 0.25


def place(buf, sig, start):
    end = min(len(buf), start + len(sig))
    if start < len(buf):
        buf[start:end] += sig[: end - start]


def reverb(x, size=0.6, mix=0.25):
    ir_len = int(SR * (0.8 + 2.2 * size))
    t = np.arange(ir_len) / SR
    ir = rng.standard_normal(ir_len) * np.exp(-t * (6 - 4 * size))
    ir = lp_fast(ir, 6000)
    ir /= np.sqrt(np.sum(ir ** 2)) + 1e-9
    wet = np.fft.irfft(np.fft.rfft(x, len(x) + ir_len) * np.fft.rfft(ir, len(x) + ir_len))[: len(x)]
    return x * (1 - mix) + wet * mix * 0.9


def stereo(l, r):
    return np.stack([l, r], axis=1)


def master(st, target=0.89):
    st = st - st.mean(axis=0)
    peak = np.max(np.abs(st)) + 1e-9
    st = st / peak * target
    # gentle soft clip glue
    return np.tanh(st * 1.15) / np.tanh(1.15)


def chord_tones(root, quality, octave):
    base = NOTES[root] + 12 * (octave - 4) - 9
    iv = {"min": [0, 3, 7], "maj": [0, 4, 7], "min7": [0, 3, 7, 10], "maj7": [0, 4, 7, 11], "7": [0, 4, 7, 10], "sus2": [0, 2, 7]}[quality]
    return [440.0 * 2 ** ((base + i) / 12) for i in iv]


# ---------------------------------------------------------------- tracks

def track_glass_horizon():
    bpm = 100
    beat = int(SR * 60 / bpm)
    bars = 32
    n = beat * 4 * bars
    L = np.zeros(n); R = np.zeros(n)
    prog = [("A", "min"), ("F", "maj"), ("C", "maj"), ("G", "maj")]
    for bar in range(bars):
        root, q = prog[bar % 4]
        start = bar * beat * 4
        tones = chord_tones(root, q, 3)
        pad = sum(osc(f, beat * 4, "saw", d) for f in tones for d in (-0.004, 0.004))
        pad = lp_fast(pad, 1400 + 600 * np.sin(bar / 3)) * env(beat * 4, 0.6, 0.5, 0.8, 0.8) * 0.12
        place(L, pad, start); place(R, pad, start)
        # arpeggio 16ths
        arp = chord_tones(root, q, 5)
        for s in range(16):
            f = arp[[0, 1, 2, 1][s % 4]] * (2 if s % 8 == 7 else 1)
            note = osc(f, beat // 4, "square") * env(beat // 4, 0.002, 0.05, 0.3, 0.05) * 0.06
            note = lp_fast(note, 3500)
            pan = 0.5 + 0.35 * np.sin(s / 2.5)
            if bar >= 4:
                place(L, note * (1 - pan), start + s * beat // 4)
                place(R, note * pan, start + s * beat // 4)
        # bass
        bf = hz(root, 2)
        for b in range(8):
            bn = lp_fast(osc(bf, beat // 2, "saw"), 500) * env(beat // 2, 0.005, 0.1, 0.7, 0.05) * 0.35
            if bar >= 8:
                place(L, bn, start + b * beat // 2); place(R, bn, start + b * beat // 2)
        if bar >= 8 and bar < 30:
            for b in range(4):
                place(L, kick(beat) * 0.8, start + b * beat); place(R, kick(beat) * 0.8, start + b * beat)
                if b % 2 == 1:
                    sn = snare(beat); place(L, sn * 0.5, start + b * beat); place(R, sn * 0.5, start + b * beat)
                for h in range(2):
                    hh = hat(beat // 2, h == 1); place(L, hh * 0.7, start + b * beat + h * beat // 2); place(R, hh, start + b * beat + h * beat // 2)
    L = reverb(L, 0.7, 0.3); R = reverb(R, 0.75, 0.3)
    return master(stereo(L, R)), "Glass Horizon", "Synthwave"


def track_low_orbit():
    bpm = 78
    beat = int(SR * 60 / bpm)
    bars = 24
    n = beat * 4 * bars
    L = np.zeros(n); R = np.zeros(n)
    prog = [("D", "min7"), ("G", "7"), ("C", "maj7"), ("A", "min7")]
    for bar in range(bars):
        root, q = prog[bar % 4]
        start = bar * beat * 4
        # electric-piano-ish chords: sine + soft 2nd harmonic, swung stabs
        for hit, length in [(0, 3), (2.5, 1.5)]:
            nlen = int(beat * length)
            ch = sum(osc(f, nlen, "sine") + 0.3 * osc(2 * f, nlen, "sine") for f in chord_tones(root, q, 4))
            ch *= env(nlen, 0.01, 0.6, 0.35, 0.4) * 0.09
            trem = 1 + 0.15 * np.sin(2 * np.pi * 4.5 * np.arange(nlen) / SR)
            place(L, ch * trem, start + int(hit * beat)); place(R, ch * (2 - trem), start + int(hit * beat))
        bf = hz(root, 2)
        bass = lp_fast(osc(bf, beat * 2, "tri"), 300) * env(beat * 2, 0.02, 0.4, 0.6, 0.3) * 0.45
        place(L, bass, start); place(R, bass, start)
        place(L, bass * 0.8, start + beat * 2 + beat // 2); place(R, bass * 0.8, start + beat * 2 + beat // 2)
        if bar >= 2:
            swing = int(beat * 0.08)
            for b in range(4):
                if b in (0, 2) or (b == 3 and bar % 2):
                    place(L, kick(beat) * 0.7, start + b * beat); place(R, kick(beat) * 0.7, start + b * beat)
                if b in (1, 3):
                    s = lp_fast(snare(beat), 3500) * 0.55
                    place(L, s, start + b * beat); place(R, s, start + b * beat)
                for h in range(2):
                    off = start + b * beat + h * (beat // 2) + (swing if h else 0)
                    hh = lp_fast(hat(beat // 3), 9000) * 0.5
                    place(L, hh, off); place(R, hh * 0.8, off)
    # vinyl-ish noise bed
    noise = lp_fast(rng.standard_normal(n), 3000) * 0.006
    L += noise; R += noise
    L = reverb(L, 0.5, 0.22); R = reverb(R, 0.55, 0.22)
    return master(stereo(L, R)), "Low Orbit", "Lo-fi"


def track_night_circuit():
    bpm = 124
    beat = int(SR * 60 / bpm)
    bars = 40
    n = beat * 4 * bars
    L = np.zeros(n); R = np.zeros(n)
    prog = [("F#", "min"), ("D", "maj"), ("A", "maj"), ("E", "maj")]
    for bar in range(bars):
        root, q = prog[(bar // 2) % 4]
        start = bar * beat * 4
        # driving offbeat bass
        bf = hz(root, 2)
        for b in range(4):
            bn = lp_fast(osc(bf, beat // 2, "saw", 0.002), 700 + 300 * (bar % 4)) * env(beat // 2, 0.003, 0.08, 0.5, 0.05) * 0.4
            if bar >= 4:
                place(L, bn, start + b * beat + beat // 2); place(R, bn, start + b * beat + beat // 2)
        # stab chords on the "and" of 2 and 4
        if bar >= 8:
            for b in (1, 3):
                st = sum(osc(f, beat // 3, "saw", d) for f in chord_tones(root, q, 4) for d in (-0.006, 0.006))
                st = lp_fast(st, 2500) * env(beat // 3, 0.002, 0.1, 0.2, 0.08) * 0.07
                place(L, st, start + b * beat + beat // 2); place(R, st * 0.9, start + b * beat + beat // 2)
        # lead melody (simple, original) in the second half
        if 16 <= bar < 36:
            mel = [0, 2, 3, 7, 5, 3, 2, 0]
            scale_root = NOTES[root] + 12 * 1 - 9
            for i, m in enumerate(mel):
                f = 440 * 2 ** ((scale_root + m) / 12)
                nt = osc(f, beat // 2, "square") * env(beat // 2, 0.005, 0.1, 0.4, 0.08) * 0.05
                place(L, lp_fast(nt, 3000) * 0.8, start + i * beat // 2); place(R, lp_fast(nt, 3000), start + i * beat // 2 + 900)
        if 4 <= bar < 38:
            for b in range(4):
                place(L, kick(beat) * 0.85, start + b * beat); place(R, kick(beat) * 0.85, start + b * beat)
                if b in (1, 3) and bar >= 8:
                    cl = snare(beat) * 0.45; place(L, cl, start + b * beat); place(R, cl, start + b * beat)
                hh = hat(beat // 2, bar % 4 == 3)
                place(L, hh * 0.6, start + b * beat + beat // 2); place(R, hh * 0.8, start + b * beat + beat // 2)
    L = reverb(L, 0.45, 0.2); R = reverb(R, 0.5, 0.2)
    return master(stereo(L, R)), "Night Circuit", "Electronic"


def track_tidewater():
    secs = 80
    n = SR * secs
    L = np.zeros(n); R = np.zeros(n)
    chords = [("E", "sus2"), ("C#", "min7"), ("A", "maj7"), ("B", "sus2")]
    seg = n // 8
    for i in range(8):
        root, q = chords[i % 4]
        tones = chord_tones(root, q, 3) + [chord_tones(root, q, 4)[0]]
        pad = sum(osc(f, seg * 2, "tri", d) for f in tones for d in (-0.003, 0.0, 0.003))
        pad = lp_fast(pad, 1200) * env(seg * 2, 3.0, 1.0, 0.8, 3.0) * 0.07
        place(L, pad, i * seg); place(R, pad, i * seg + 400)
    # sparse bell notes
    for k in range(40):
        t0 = int(rng.uniform(2, secs - 4) * SR)
        f = hz(["E", "G#", "B", "C#", "F#"][k % 5], 5)
        nlen = SR * 3
        bell = (osc(f, nlen, "sine") + 0.4 * osc(f * 2.76, nlen, "sine")) * np.exp(-np.arange(nlen) / SR * 1.6) * 0.05
        p = rng.uniform(0.2, 0.8)
        place(L, bell * (1 - p), t0); place(R, bell * p, t0)
    # ocean-like filtered noise swells
    noise = lp_fast(rng.standard_normal(n), 900)
    swell = 0.5 + 0.5 * np.sin(2 * np.pi * np.arange(n) / SR / 9.0)
    L += noise * swell * 0.03; R += np.roll(noise, 3000) * swell * 0.03
    L = reverb(L, 1.0, 0.45); R = reverb(R, 1.0, 0.45)
    return master(stereo(L, R), 0.8), "Tidewater", "Ambient"


# ---------------------------------------------------------------- output

def cover(title, palette, seed):
    S = 600
    r = np.random.default_rng(seed)
    img = Image.new("RGB", (S, S), palette[0])
    d = ImageDraw.Draw(img)
    for _ in range(7):
        x, y = r.integers(-100, S, 2)
        rad = int(r.integers(120, 320))
        col = palette[int(r.integers(1, len(palette)))]
        d.ellipse([x, y, x + rad, y + rad], fill=col)
    img = img.filter(ImageFilter.GaussianBlur(60))
    d = ImageDraw.Draw(img)
    for i in range(24):
        h = int(40 + 200 * abs(np.sin(i * 0.55 + seed)))
        x = 60 + i * 20
        d.rounded_rectangle([x, S - 80 - h, x + 10, S - 80], radius=5, fill=(255, 255, 255))
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=88)
    return buf.getvalue()


def write_mp3(audio, title, genre, n, art):
    os.makedirs(OUT, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        wav_path = os.path.join(tmp, "t.wav")
        art_path = os.path.join(tmp, "c.jpg")
        with open(art_path, "wb") as f:
            f.write(art)
        pcm = (np.clip(audio, -1, 1) * 32767).astype("<i2")
        with wave.open(wav_path, "wb") as w:
            w.setnchannels(2)
            w.setsampwidth(2)
            w.setframerate(SR)
            w.writeframes(pcm.tobytes())
        out = os.path.join(OUT, f"{n:02d} {title}.mp3")
        subprocess.run([
            "ffmpeg", "-loglevel", "error", "-y", "-i", wav_path, "-i", art_path,
            "-map", "0:a", "-map", "1:v", "-c:a", "libmp3lame", "-b:a", "160k", "-c:v", "mjpeg",
            "-id3v2_version", "3", "-metadata:s:v", "title=Album cover", "-metadata:s:v", "comment=Cover (front)",
            "-metadata", f"title={title}", "-metadata", "artist=SONORA Originals",
            "-metadata", "album=Starter Collection", "-metadata", f"genre={genre}",
            "-metadata", f"track={n}", "-metadata", "date=2026",
            "-metadata", "copyright=CC0 1.0 — public domain", out,
        ], check=True)
        print("wrote", out)


if __name__ == "__main__":
    palettes = [
        [(20, 14, 48), (120, 60, 220), (40, 170, 240), (240, 90, 200)],
        [(28, 22, 30), (200, 120, 90), (90, 70, 160), (60, 140, 150)],
        [(8, 10, 22), (30, 200, 220), (110, 50, 240), (20, 90, 200)],
        [(10, 30, 40), (40, 150, 170), (120, 200, 210), (70, 90, 180)],
    ]
    for i, fn in enumerate([track_glass_horizon, track_low_orbit, track_night_circuit, track_tidewater], start=1):
        audio, title, genre = fn()
        write_mp3(audio, title, genre, i, cover(title, palettes[i - 1], i * 11))
