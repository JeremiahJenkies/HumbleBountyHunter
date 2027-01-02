// Blurring a canvas in every web view: Windows' has a canvas filter, the Mac's (WebKit) doesn't.

export const hasFilter = () => typeof CanvasRenderingContext2D !== "undefined" && "filter" in CanvasRenderingContext2D.prototype;

/** Three box blurs in a row look like a real (Gaussian) one. RGBA in place, colours weighted by
 *  their opacity so transparent edges don't turn dark. */
export function boxBlur(px: Uint8ClampedArray, w: number, h: number, radius: number, saturate = 1) {
  const r = Math.max(1, Math.round(radius));
  const a = new Float32Array(px.length), b = new Float32Array(px.length);
  for (let i = 0; i < px.length; i += 4) { const k = px[i + 3] / 255; a[i] = px[i] * k; a[i + 1] = px[i + 1] * k; a[i + 2] = px[i + 2] * k; a[i + 3] = px[i + 3]; }
  const pass = (src: Float32Array, dst: Float32Array, n: number, lines: number, step: number, next: number) => {
    const size = 2 * r + 1;
    for (let l = 0; l < lines; l++) for (let c = 0; c < 4; c++) {
      const o = l * next + c, at = (i: number) => src[o + Math.min(n - 1, Math.max(0, i)) * step];
      let sum = 0;
      for (let i = -r; i <= r; i++) sum += at(i);
      for (let i = 0; i < n; i++) { dst[o + i * step] = sum / size; sum += at(i + r + 1) - at(i - r); }
    }
  };
  for (let k = 0; k < 3; k++) { pass(a, b, w, h, 4, w * 4); pass(b, a, h, w, w * 4, 4); }
  for (let i = 0; i < px.length; i += 4) {
    const k = a[i + 3] > 0 ? 255 / a[i + 3] : 0;
    const [x, y, z] = [a[i] * k, a[i + 1] * k, a[i + 2] * k], grey = 0.2126 * x + 0.7152 * y + 0.0722 * z;
    px[i] = grey + (x - grey) * saturate; px[i + 1] = grey + (y - grey) * saturate; px[i + 2] = grey + (z - grey) * saturate; px[i + 3] = a[i + 3];
  }
}

/** Draw `img` into `ctx`'s canvas, blurred by `sigma` pixels. */
export function drawBlurred(ctx: CanvasRenderingContext2D, img: CanvasImageSource, x: number, y: number, w: number, h: number, sigma: number, saturate = 1) {
  if (hasFilter()) {
    ctx.filter = `blur(${sigma}px) saturate(${saturate})`;
    ctx.drawImage(img, x, y, w, h);
    ctx.filter = "none";
    return;
  }
  const { width, height } = ctx.canvas;
  ctx.drawImage(img, x, y, w, h);
  const d = ctx.getImageData(0, 0, width, height);
  boxBlur(d.data, width, height, sigma * 0.94, saturate); // three boxes of this radius ≈ that sigma
  ctx.putImageData(d, 0, 0);
}
