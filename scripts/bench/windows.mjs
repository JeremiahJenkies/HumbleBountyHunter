// Drives the real app on Windows through WebView2's debugging port and measures memory.
// node scripts/bench/windows.mjs <label=exe> [<label=exe> ...]
// Extra WebView2 flags per variant: label=exe|--flag --flag
import { execFileSync, spawn } from "node:child_process";
import { appendFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const ids = ["app.sonora.player"];
const wipe = () => { for (const i of ids) for (const d of [process.env.APPDATA, process.env.LOCALAPPDATA]) try { rmSync(join(d, i), { recursive: true, force: true }); } catch { /* in use */ } };
const measure = (pid) => JSON.parse(execFileSync("powershell", ["-NoProfile", "-File", "scripts/bench/measure.ps1", "-Root", String(pid)], { encoding: "utf8" }));
const median = (a) => a.sort((x, y) => x - y)[Math.floor(a.length / 2)];
async function sample(pid) {
  const runs = [];
  for (let i = 0; i < 3; i++) { runs.push(measure(pid)); await wait(1500); }
  const sum = (r, f) => r.filter(f).reduce((a, p) => a + p.mb, 0);
  return { total: median(runs.map((r) => sum(r, () => true))), app: median(runs.map((r) => sum(r, (p) => p.type === "app"))), detail: runs[2].map((p) => `${p.type} ${p.mb}`).join(", ") };
}

const rows = [];
for (const arg of process.argv.slice(2)) {
  const [label, rest] = [arg.slice(0, arg.indexOf("=")), arg.slice(arg.indexOf("=") + 1)];
  const [exe, flags = ""] = rest.split("|");
  wipe();
  const port = 9300 + rows.length;
  // WebView2 ignores the environment variable in elevated processes, but honours the policy key.
  for (const hive of ["HKLM", "HKCU"]) execFileSync("reg", ["add", `${hive}\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments`, "/v", "*", "/t", "REG_SZ", "/d", `--remote-debugging-port=${port} --remote-allow-origins=* ${flags}`, "/f"], { stdio: "ignore" });
  const child = spawn(exe, [], { stdio: "inherit" });
  const r = { label };
  try {
    let b, why;
    for (let i = 0; i < 40 && !b; i++) { await wait(1000); b = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch((e) => { why = e; return null; }); }
    if (!b) { r.idle = await sample(child.pid); throw new Error(`no debugging connection: ${why}`); }
    const page = b.contexts()[0].pages()[0];
    const errors = []; page.on("pageerror", (e) => errors.push(e.message));
    const call = (c, a = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [c, a]);
    await wait(5000);
    // First-run choice, when the version has one.
    await page.click("[data-mode=files]", { timeout: 1500 }).catch(() => {});
    await wait(15000);
    r.idle = await sample(child.pid);
    const play = async (speed) => {
      const t = await call("library_tracks", { query: { sort: "title", desc: false, limit: 10, offset: 0 } });
      if (t.rows.length) { await call("player_load", { trackId: t.rows[0].id, startSecs: 0, autoplay: true }); await call("player_set_params", { params: { speed } }).catch(() => {}); }
      return t.rows.length;
    };
    r.tracks = await play(1);
    await wait(8000);
    r.status = (await call("player_status").catch(() => ({}))).state;
    r.playing = await sample(child.pid);
    for (const name of ["Viral Audio", "Equalizer", "Wrapped", "Settings", "Discover", "Home"]) { await page.click(`nav >> text="${name}"`, { timeout: 4000 }).catch(() => {}); await wait(1200); }
    r.browsed = await sample(child.pid);
    r.widevine = await page.evaluate(async () => { try { await navigator.requestMediaKeySystemAccess("com.widevine.alpha", [{ initDataTypes: ["cenc"], audioCapabilities: [{ contentType: 'audio/mp4; codecs="mp4a.40.2"', robustness: "SW_SECURE_CRYPTO" }] }]); return "yes"; } catch (e) { return String(e); } });
    await page.screenshot({ path: `bench-${label.replace(/\W+/g, "-")}.png` }).catch(() => {});
    // Closed to the tray, music still playing.
    await call("settings_set", { key: "trayUnload", value: true });
    await play(1);
    await wait(1000);
    await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("plugin:window|close", { label: "main" })).catch(() => {});
    await wait(15000);
    r.tray = await sample(child.pid);
    // Open it again from the tray: a second launch shows the running app.
    const t0 = Date.now();
    spawn(exe, [], { stdio: "ignore" });
    for (let i = 0; i < 20 && !r.reopened; i++) {
      await wait(500);
      const b2 = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => null);
      const pg = b2?.contexts()[0]?.pages().find((x) => !x.url().startsWith("about"));
      if (pg && (await pg.locator("nav").count().catch(() => 0))) r.reopened = `${Date.now() - t0} ms, ${(await pg.evaluate(() => window.__TAURI_INTERNALS__.invoke("player_status"))).state}`;
    }
    r.errors = errors.slice(0, 5);
  } catch (e) { r.error = String(e).slice(0, 300); }
  try { execFileSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" }); } catch { /* already gone */ }
  await wait(3000);
  rows.push(r);
  console.log(JSON.stringify(r, null, 1));
}
const f = (x) => (x ? `${x.total.toFixed(0)} (${x.app.toFixed(0)})` : "–");
const md = ["| Version | Idle | Playing | After visiting 6 pages | Tray, playing | Reopened from tray |", "|---|---|---|---|---|---|", ...rows.map((r) => `| ${r.label} | ${f(r.idle)} | ${f(r.playing)} | ${f(r.browsed)} | ${f(r.tray)} | ${r.reopened ?? "no"} |`), "", "MB of private memory for all processes together (app process alone in brackets)."].join("\n");
console.log(md);
if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, md + "\n");
