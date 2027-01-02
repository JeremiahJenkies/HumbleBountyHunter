import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { BUILTIN_THEMES, checkCss, parseTheme, THEME_GUIDE } from "./theme";

describe("themes", () => {
  it("accepts the built-in and example themes unchanged by a round trip", () => {
    for (const t of BUILTIN_THEMES) expect(parseTheme(JSON.stringify(t))).toMatchObject(JSON.parse(JSON.stringify({ name: t.name, colors: t.colors, css: t.css })));
    for (const f of readdirSync("examples/themes")) expect(parseTheme(readFileSync(`examples/themes/${f}`, "utf8"), f).loader).toBeTruthy();
  });
  it("reads a Markdown answer and plain CSS files", () => {
    expect(parseTheme('Here you go:\n```json\n{"hbhTheme":1,"name":"A"}\n```\nEnjoy!').name).toBe("A");
    expect(parseTheme(".btn { color: red }", "C:\\themes\\Cool Look.css")).toMatchObject({ name: "Cool Look", css: ".btn { color: red }" });
  });
  it("explains what is wrong", () => {
    expect(() => parseTheme("{nope")).toThrow(/valid JSON/);
    expect(() => parseTheme('{"name":"x"}')).toThrow(/hbhTheme/);
    expect(() => parseTheme('{"hbhTheme":1,"colors":{"accent":"red"}}')).toThrow(/#8b5cf6/);
    expect(() => parseTheme('{"hbhTheme":1,"loader":{"type":"explode"}}')).toThrow(/code-rain/);
    expect(() => parseTheme('{"hbhTheme":1,"loader":{"type":"custom"}}')).toThrow(/layers/);
    expect(() => parseTheme("hello")).toThrow();
  });
  it("keeps the internet out of theme CSS", () => {
    for (const bad of [
      '@import "https://x.y/a.css";', ".a{background:url(https://x.y/t.png)}", '.a{background:url("//x.y/t.png")}', ".a{background:u\\72l(https://x.y)}",
      ".a{background:/**/url(/*x*/http://x.y)}", '.a{background:image-set("https://x.y/a.png" 1x)}', ".a{color:red", '.a{background:url(data:text/html,hi)}',
    ]) expect(() => checkCss(bad), bad).toThrow();
    for (const ok of ['.a::after{content:"\\2665"}', ".a{background:url(data:image/png;base64,AAAA)}", '.a{background:url("data:image/svg+xml,%3Csvg xmlns=\'http://www.w3.org/2000/svg\'/%3E")}', ".a{fill:url(#grad)}"]) expect(checkCss(ok)).toBe(ok);
  });
  it("limits numbers and names so a theme can't break the app", () => {
    const t = parseTheme('{"hbhTheme":1,"glass":{"blur":999},"loader":{"type":"custom","minMs":99999,"layers":[{"text":"x","class":"a\\"><b","count":9999}]}}');
    expect(t.glass?.blur).toBe(40);
    expect(t.loader?.minMs).toBe(6000);
    expect(t.loader?.layers?.[0]).toMatchObject({ class: "ab", count: 60 });
  });
  it("keeps docs/THEMES.md the same as the in-app instructions", () => {
    expect(readFileSync("docs/THEMES.md", "utf8").replace(/\r\n/g, "\n")).toContain(THEME_GUIDE);
  });
  it("documents every loader type in the guide", () => {
    for (const k of ["logo", "code-rain", "bars", "orbit", "custom", "none"]) expect(THEME_GUIDE).toContain(`"${k}"`);
  });
});
