// Light from a cover: the picture is blurred once into a tiny canvas that is then stretched. It
// looks like a big live blur, without the graphics card having to redo it on every frame.
import { useEffect, useRef } from "react";

const W = 72, H = 48;

export function Glow({ src, className }: { src: string | null; className: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current, ctx = c?.getContext("2d");
    if (!c || !ctx || !src) return;
    let live = true;
    const img = new Image();
    img.onload = () => {
      if (!live) return;
      ctx.clearRect(0, 0, W, H);
      ctx.filter = "blur(7px) saturate(1.6)";
      // Cover the canvas, with room so the blur never fades at the edges.
      const k = Math.max((W + 40) / img.width, (H + 40) / img.height), w = img.width * k, h = img.height * k;
      ctx.drawImage(img, (W - w) / 2, (H - h) / 2, w, h);
    };
    img.src = src;
    return () => { live = false; };
  }, [src]);
  return <canvas ref={ref} width={W} height={H} className={className} aria-hidden />;
}
