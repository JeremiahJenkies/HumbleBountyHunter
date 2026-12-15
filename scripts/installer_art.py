"""Installer artwork for the Windows NSIS setup (neon synthwave, matching the app icon).

Writes src-tauri/windows/sidebar.bmp (164x314, welcome/finish pages) and header.bmp (150x57,
top of the other pages). Needs: pip install cairocffi pillow.  Run from the repo root.
"""
import math
import random

import cairocffi as cairo
from PIL import Image, ImageDraw, ImageFont

K = 4  # draw at 4x, then downsample for clean edges
SORA = "node_modules/@fontsource/sora/files/sora-latin-{w}-normal.woff"
OUT = "src-tauri/windows/"


def surface(w, h):
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
    return s, cairo.Context(s)


def to_pil(s):
    buf = s.get_data()
    img = Image.frombuffer("RGBA", (s.get_width(), s.get_height()), bytes(buf), "raw", "BGRA", 0, 1)
    return img.copy()


def gradient_text(size, text, font, stops):
    """Text filled with a horizontal gradient, as an RGBA image."""
    f = ImageFont.truetype(font, size)
    x0, y0, x1, y1 = f.getbbox(text)
    w, h = x1 + 4, y1 + 4
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).text((0, 0), text, font=f, fill=255)
    grad = Image.new("RGBA", (w, h))
    px = grad.load()
    for x in range(w):
        t = x / max(1, w - 1)
        for i in range(len(stops) - 1):
            (ta, ca), (tb, cb) = stops[i], stops[i + 1]
            if ta <= t <= tb:
                u = (t - ta) / (tb - ta)
                col = tuple(int(ca[k] + (cb[k] - ca[k]) * u) for k in range(3))
                break
        for y in range(h):
            px[x, y] = col + (255,)
    grad.putalpha(mask)
    return grad, (x0, y0)


def sidebar():
    W, H = 164 * K, 314 * K
    s, c = surface(W, H)
    g = cairo.LinearGradient(0, 0, 0, H)
    for t, col in [(0, (0.035, 0.03, 0.12)), (0.42, (0.11, 0.05, 0.27)), (0.66, (0.31, 0.07, 0.42)), (0.78, (0.50, 0.10, 0.45)), (1, (0.16, 0.035, 0.25))]:
        g.add_color_stop_rgb(t, *col)
    c.set_source(g)
    c.paint()
    cx, sy, sr, rr = W / 2, H * 0.50, 150, 205
    for (x, y, r, col, a) in [(cx, sy + 60, 520, (1.0, 0.28, 0.62), 0.38), (60, 220, 380, (0.35, 0.25, 1.0), 0.25), (W - 40, 420, 320, (0.15, 0.75, 1.0), 0.16)]:
        rg = cairo.RadialGradient(x, y, 0, x, y, r)
        rg.add_color_stop_rgba(0, *col, a)
        rg.add_color_stop_rgba(1, *col, 0)
        c.set_source(rg)
        c.paint()
    random.seed(7)
    for _ in range(70):
        x, y = random.uniform(16, W - 16), random.uniform(250, H * 0.62)
        if math.hypot(x - cx, y - sy) < rr + 40:
            continue
        c.arc(x, y, random.choice([2.0, 2.6, 3.2, 4.0]), 0, 2 * math.pi)
        c.set_source_rgba(0.92, 0.9, 1.0, random.uniform(0.3, 0.9))
        c.fill()
    # Sun with the classic stripes.
    sun, sc = surface(W, H)
    sg = cairo.LinearGradient(0, sy - sr, 0, sy + sr)
    for t, col in [(0, (1.0, 0.90, 0.42)), (0.45, (1.0, 0.58, 0.26)), (0.78, (1.0, 0.30, 0.48)), (1, (0.92, 0.16, 0.62))]:
        sg.add_color_stop_rgb(t, *col)
    sc.arc(cx, sy, sr, 0, 2 * math.pi)
    sc.set_source(sg)
    sc.fill()
    sc.set_operator(cairo.OPERATOR_CLEAR)
    y, gap = sy + 8, 4.0
    while y < sy + sr:
        sc.rectangle(0, y, W, gap)
        sc.fill()
        y += gap + 18 - gap * 1.1
        gap *= 1.34
    c.set_source_surface(sun)
    c.paint()
    # Cyan reticle.
    c.set_source_rgb(0.42, 0.92, 1.0)
    c.set_line_cap(cairo.LINE_CAP_ROUND)
    c.set_line_width(14)
    gp = math.radians(9)
    for q in range(4):
        c.new_path()
        c.arc(cx, sy, rr, q * math.pi / 2 + gp, (q + 1) * math.pi / 2 - gp)
        c.stroke()
    for q in range(4):
        a = q * math.pi / 2
        c.new_path()
        c.move_to(cx + math.cos(a) * (rr + 18), sy + math.sin(a) * (rr + 18))
        c.line_to(cx + math.cos(a) * (rr + 58), sy + math.sin(a) * (rr + 58))
        c.stroke()
    # Skyline: towers rise like equaliser bars.
    base = H
    far = [200, 260, 230, 320, 280, 240, 340, 300, 260, 330, 290, 250]
    fw = W / len(far)
    for i, h in enumerate(far):
        bx, top = i * fw + 4, base - 120 - h * 0.62
        c.rectangle(bx, top, fw - 8, base - top)
        c.set_source_rgba(0.24, 0.08, 0.36, 0.92)
        c.fill()
    heights = [120, 170, 140, 215, 260, 190, 300, 240, 205, 270, 180, 150, 210, 130]
    w = W / len(heights)
    bars = []
    for i, h in enumerate(heights):
        bx, top = i * w + 2, base - 60 - h
        bars.append((bx, w - 4, top))
        c.rectangle(bx, top, w - 4, base - top)
        c.set_source_rgb(0.06, 0.025, 0.13)
        c.fill()
    for bx, bw, top in bars:
        c.rectangle(bx, top, bw, 4)
        c.set_source_rgba(1.0, 0.42, 0.72, 0.85)
        c.fill()
    random.seed(3)
    for bx, bw, top in bars:
        for r in range(int((base - top - 30) / 30)):
            if random.random() < 0.3:
                c.rectangle(bx + 8 + random.choice([0, bw * 0.45]), top + 20 + r * 30, 8, 11)
                c.set_source_rgba(*random.choice([(0.35, 0.95, 1.0), (1.0, 0.45, 0.75), (1.0, 0.82, 0.45)]), 0.85)
                c.fill()
    img = to_pil(s)
    # Wordmark.
    top, _ = gradient_text(40, "H U M B L E", SORA.format(w=600), [(0, (150, 230, 255)), (1, (200, 170, 255))])
    word, _ = gradient_text(68, "BountyHunter", SORA.format(w=700), [(0, (255, 120, 190)), (0.5, (200, 120, 255)), (1, (110, 225, 255))])
    img.alpha_composite(top, ((W - top.width) // 2, 92))
    img.alpha_composite(word, ((W - word.width) // 2, 140))
    img = img.convert("RGB").resize((164, 314), Image.LANCZOS)
    img.save(OUT + "sidebar.bmp")
    return img


def header():
    W, H = 150 * K, 57 * K
    img = Image.new("RGBA", (W, H), (255, 255, 255, 255))
    icon = Image.open("src-tauri/icons/app-icon.png").convert("RGBA").resize((46 * K, 46 * K), Image.LANCZOS)
    img.alpha_composite(icon, (4 * K, (H - icon.height) // 2))
    a, _ = gradient_text(44, "Humble", SORA.format(w=600), [(0, (26, 18, 64)), (1, (40, 28, 90))])
    b, _ = gradient_text(44, "BountyHunter", SORA.format(w=700), [(0, (192, 38, 211)), (0.55, (124, 58, 237)), (1, (8, 145, 178))])
    x = 4 * K + icon.width + 7 * K
    img.alpha_composite(a, (x, 38))
    img.alpha_composite(b, (x, 38 + 52))
    img = img.convert("RGB").resize((150, 57), Image.LANCZOS)
    img.save(OUT + "header.bmp")
    return img


if __name__ == "__main__":
    sidebar()
    header()
