// The loading screen. Shown while the app starts, then plays its exit and is removed completely,
// so it costs nothing once the app is running.
import { useEffect, useLayoutEffect, useRef, type CSSProperties } from "react";
import { setSheet, type LoaderSpec } from "../lib/theme";
import { Logo } from "./Chrome";

const GLYPHS = "アイウエオカキクケコサシスセソタチツテト0123456789<>/\\{}[]=+*#$%&";

/** Columns of falling glyphs on one small canvas at about 24 frames a second. */
function CodeRain({ color = "#22c55e", characters, speed = 1 }: LoaderSpec) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current!;
    const g = c.getContext("2d")!;
    const chars = [...(characters ?? GLYPHS)];
    const size = 16;
    let drops: number[] = [];
    const fit = () => {
      c.width = c.clientWidth;
      c.height = c.clientHeight;
      drops = Array.from({ length: Math.ceil(c.width / size) }, (_, i) => drops[i] ?? Math.random() * -40);
    };
    fit();
    const draw = () => {
      // Fade what's there instead of painting black, so a see-through window stays see-through.
      g.globalCompositeOperation = "destination-in";
      g.fillStyle = "rgba(0,0,0,0.88)";
      g.fillRect(0, 0, c.width, c.height);
      g.globalCompositeOperation = "source-over";
      g.font = `${size}px ui-monospace, Consolas, monospace`;
      drops.forEach((y, i) => {
        const ch = () => chars[(Math.random() * chars.length) | 0];
        const row = Math.floor(y);
        g.fillStyle = color;
        g.fillText(ch(), i * size, (row - 1) * size);
        g.fillStyle = "#eafff0";
        g.fillText(ch(), i * size, row * size);
        drops[i] = y * size > c.height && Math.random() > 0.94 ? 0 : y + 1;
      });
    };
    for (let i = 0; i < 30; i++) draw();
    const id = window.setInterval(draw, 42 / speed);
    window.addEventListener("resize", fit);
    return () => { window.clearInterval(id); window.removeEventListener("resize", fit); c.width = c.height = 0; };
  }, [color, characters, speed]);
  return <canvas ref={ref} className="hbh-rain" />;
}

export function Loader({ spec, leaving, contained }: { spec: LoaderSpec; leaving: boolean; contained?: boolean }) {
  const s = spec.speed ?? 1;
  useLayoutEffect(() => { setSheet("loader", spec.type === "custom" ? spec.css : undefined); return () => setSheet("loader", undefined); }, [spec]);
  const style = {
    "--l1": spec.color ?? "rgb(var(--accent))", "--l2": spec.color2 ?? spec.color ?? "rgb(var(--accent2))", "--ls": String(1 / s),
  } as CSSProperties;
  return (
    <div className={`hbh-loader ${contained ? "contained" : "drag"} ${spec.transparent ? "" : "solid"} ${leaving ? "leaving" : ""} type-${spec.type}`} style={style} role="status" aria-label="Loading">
      {spec.type === "code-rain" && <CodeRain {...spec} />}
      <div className="hbh-loader-mid">
        {spec.type === "logo" && (
          <div className="hbh-logo">
            <i /><i /><i />
            {spec.image ? <img src={spec.image} alt="" /> : <Logo size={96} />}
          </div>
        )}
        {spec.type === "bars" && <div className="hbh-bars">{Array.from({ length: 9 }, (_, i) => <i key={i} style={{ "--i": i } as CSSProperties} />)}</div>}
        {spec.type === "orbit" && <div className="hbh-orbit">{Array.from({ length: 3 }, (_, i) => <i key={i} style={{ "--i": i } as CSSProperties} />)}<Logo size={44} /></div>}
        {spec.type === "custom" && spec.layers?.flatMap((l, k) => Array.from({ length: l.count ?? 1 }, (_, i) => (
            <div key={`${k}-${i}`} className={`hbh-layer ${l.class ?? ""}`} style={{ "--i": i } as CSSProperties}>
              {l.image && <img src={l.image} alt="" />}{l.text}
            </div>
          )))}
        {spec.text && <p className="hbh-loader-text">{spec.text}</p>}
      </div>
    </div>
  );
}
