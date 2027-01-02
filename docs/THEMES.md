# Custom themes

Themes live in Settings → Appearance → Themes. Import a `.hbhtheme.json` or `.css` file, drop it on the panel, or paste its text. Ctrl+Shift+Backspace turns any theme off. Examples: `examples/themes/`.

Format and checks: `src/lib/theme.ts`. The text below is what the **Instructions for Claude** button copies.

---

Make a theme for my music player HumbleBountyHunter. Reply with ONE JSON code block and nothing else, so I can copy it into Settings → Appearance → Themes → Paste.

What I want: <describe the look and the loading animation here>

FORMAT
{
  "hbhTheme": 1,
  "name": "Theme name",
  "author": "optional",
  "colors": { "background": "#0b0c12", "accent": "#8b5cf6", "accent2": "#38bdf8" },
  "glass": { "blur": 24, "opacity": 1 },
  "corners": "round",
  "css": "extra CSS for the whole app",
  "loader": { ... }
}
Only hbhTheme and name are required. Colours are #rrggbb. glass.blur is 0-40, glass.opacity 0.3-2, corners is round, soft or sharp.

LOADER (shown while the app starts)
- type: "logo" (logo in the middle that expands out), "code-rain" (glyphs falling in columns), "bars" (equaliser bars), "orbit" (dots circling), "custom", or "none".
- All types: transparent (true = the window is see-through and only the animation floats on the desktop), color, color2, text (short line underneath), speed (0.25-4), minMs (0-6000, shortest time shown).
- logo: image (optional data:image/... picture instead of the app logo).
- code-rain: characters (optional string of glyphs to use).
- custom: layers, a list of { "text": "...", "image": "data:image/...", "class": "my-class", "count": 1 } stacked in the centre, plus css that styles and animates them. count repeats a layer; each copy gets the CSS variable --i (0, 1, 2...) for delays and rotation. Everything sits inside .hbh-loader. When loading ends, .hbh-loader gets the class .leaving for 500 ms: use it for an exit animation.

CSS YOU CAN USE
- Variables on :root: --bg (colour), --accent and --accent2 (space-separated RGB, use as rgb(var(--accent) / 0.5)), --glass-blur, --panel-alpha.
- Classes: .app-bg (window background; add !important to replace it), .app-sheet (sidebar, page and player bar), .glass (panels on the page), .glass-strong (menus, dialogs), .btn, .btn-primary, .icon-btn, .chip, .chip-on, .input, .section-title, .font-display (headings), .grad-text, .label, nav[aria-label="Main"] (sidebar), footer (player bar), input.slider (sliders).

RULES
- No @import, no web addresses, no remote fonts or pictures. Pictures must be data:image/... URLs; prefer CSS gradients or small inline SVG.
- Don't hide controls or change layout sizes. Keep text readable: the interface uses white text on dark panels.
- Animate only transform and opacity, so it stays light.
- Escape quotes and newlines correctly so the JSON is valid.
