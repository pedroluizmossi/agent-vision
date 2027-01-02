import { readFileSync } from "node:fs";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { loadHighlighter } from "./highlighter";
import { parseThemeFile, readMyThemes, type MyTheme } from "./my-themes";
import { contrast, hexToOklch, oklchToHex } from "./oklch";
import { CODE_COLORS, TERMINAL_COLORS, themeFile, THEME_VARS, type ThemeColors } from "./package-themes";
import { PALETTES } from "./palettes";
import { deriveColors, fixContrast, themeProblems, withColor } from "./theme-check";
import { ownLookCss, paletteOf } from "./theme-look";
import { currentStyle, readStyle, STYLE_KEYS, stylePatch, styleValues, type StyleKey } from "./theme-style";
import { DEFAULT_SETTINGS, parseUserSettings } from "./user-settings";

const colors: ThemeColors = Object.fromEntries(Object.keys(THEME_VARS).map((key) => [key, ["oklch(0.9 0.01 240)", "oklch(0.2 0.02 250)"]]));
const mine: MyTheme = { id: "my:abc", name: "Meu", colors, code: PALETTES.nord.code, terminal: PALETTES.nord.terminal, style: { shape: "flat", "title-font": "barlow" } };

test("uma cor vai de #rrggbb para oklch e volta igual", () => {
  for (const hex of ["#000000", "#ffffff", "#7f7f7f", "#e11d48", "#00ff00", "#0969da", "#fabd2f"]) expect(oklchToHex(hexToOklch(hex))).toBe(hex);
  expect(hexToOklch("#808080")).toMatch(/ 0 0\)$/);
  expect(contrast(hexToOklch("#000000"), hexToOklch("#ffffff"))).toBeCloseTo(21, 1);
});

test("o app e o core conhecem as mesmas cores e os mesmos estilos", () => {
  const rust = readFileSync("../crates/core/src/packages/look.rs", "utf8");
  const list = (name: string) => [...rust.match(new RegExp(`const ${name}: [^=]+=\\s*\\[([\\s\\S]*?)\\];`))![1]!.matchAll(/"([^"]+)"/g)].map((match) => match[1]!);
  expect(list("CODE")).toEqual([...CODE_COLORS]);
  expect(list("TERMINAL")).toEqual([...TERMINAL_COLORS]);
  const styles = new Map([...rust.match(/const STYLE: [\s\S]*?= \[([\s\S]*?)\n\];/)![1]!.matchAll(/\("([\w-]+)", &(\[[^\]]*\]|FONTS)\)/g)]
    .map(([, key, values]) => [key!, values === "FONTS" ? list("FONTS") : [...values!.matchAll(/"([^"]+)"/g)].map((match) => match[1]!)]));
  expect([...styles.keys()]).toEqual(Object.keys(STYLE_KEYS));
  for (const [key, values] of styles) expect(styleValues(key as StyleKey).filter((value) => value !== "ui").sort(), key).toEqual([...values].sort());
});

test("o código e o terminal seguem o tema, o app, uma paleta ou outro tema", () => {
  const from = (patch: object) => paletteOf("code", { ...DEFAULT_SETTINGS, ...patch }, [mine]);
  expect(from({})).toBeNull();
  expect(from({ preset: "gruvbox" })).toBe(PALETTES.gruvbox.code);
  expect(from({ preset: "gruvbox", codeColors: "app" })).toBeNull();
  expect(from({ codeColors: "nord" })).toBe(PALETTES.nord.code);
  expect(from({ preset: "my:abc" })).toBe(mine.code);
  expect(from({ codeColors: "my:sumiu" })).toBeNull();
  const css = ownLookCss({ ...DEFAULT_SETTINGS, preset: "my:abc", myThemes: [mine] }, [mine]);
  expect(css).toContain(':root[data-av-preset="my:abc"]');
  expect(css).toContain(`--av-code-keyword:light-dark(${PALETTES.nord.code.keyword.join(", ")})`);
  expect(css).toContain("--av-ansi-bright-white:");
  expect(ownLookCss(DEFAULT_SETTINGS, [])).toBe("");
});

test("das preferências e de um arquivo só entra tema inteiro, com cor no formato", () => {
  const evil = { ...mine, id: "my:evil", code: { ...mine.code, tag: ["red;}*{display:none", "red"] } };
  const settings = parseUserSettings({ preset: "my:abc", codeColors: "url(x)", terminalColors: "kanagawa", myThemes: [mine, evil, { ...mine, id: "pkg:a/b" }, null, 3, { id: "my:x", name: " ", colors }] });
  expect(settings).toMatchObject({ preset: "my:abc", codeColors: "theme", terminalColors: "kanagawa" });
  expect(settings.myThemes).toEqual([mine]);
  expect(readMyThemes("x")).toEqual([]);
  const { id: _id, name: _name, ...parts } = mine;
  expect(parseThemeFile(themeFile(mine))).toEqual(parts);
  expect(parseThemeFile(JSON.stringify(evil))).toBeNull();
  expect(parseThemeFile("{")).toBeNull();
  expect(parseThemeFile("null")).toBeNull();
});

test("o estilo só leva valores conhecidos, e só muda o que é diferente", () => {
  expect(readStyle({ shape: "flat", radius: "theme", "code-font": "custom", "text-font": "ui", outro: "x" })).toEqual({ shape: "flat", "text-font": "ui" });
  expect(readStyle({ shape: "theme" })).toBeUndefined();
  expect(stylePatch({ ...DEFAULT_SETTINGS, shape: "flat" }, mine.style)).toEqual({ titleFont: "barlow" });
  expect(currentStyle(DEFAULT_SETTINGS)).toBeUndefined();
  expect(currentStyle({ ...DEFAULT_SETTINGS, radius: "md", uiFont: "system", codeFont: "plex-mono" })).toEqual({ radius: "md", "code-font": "plex-mono" });
});

test("a conferência aponta a cor difícil de ler, no modo e no fundo certos", () => {
  const bad = themeProblems({ colors: { ...colors, foreground: ["oklch(0.2 0 0)", "oklch(0.3 0 0)"] } });
  expect(bad).toContainEqual(expect.objectContaining({ part: "colors", name: "foreground", face: "surface", mode: 1, least: 4.5 }));
  expect(bad.some(({ name, mode }) => name === "foreground" && mode === 0)).toBe(false);
});

test("a cor do código sai numa variável, com a do GitHub de reserva, e a do ANSI, na do terminal", async () => {
  const html = async (language: string, code: string) => renderToStaticMarkup(createElement("pre", null, ...(await loadHighlighter(language))!.highlight(code).lines.flat()));
  const json = await html("typescript", "const a = 'b' // c");
  expect(json).toMatch(/var\(--av-code-keyword, #D73A49\)/i);
  expect(json).toMatch(/var\(--av-code-keyword, #F97583\)/i);
  expect(json).toMatch(/var\(--av-code-comment, #6A737D\)/i);
  expect(json).toMatch(/var\(--av-code-string, /);
  expect(await html("ansi", "\u001b[31mfalhou\u001b[0m")).toMatch(/var\(--av-ansi-red, /);
});

test("duas cores viram um tema legível, e arrumar só mexe no que falta", () => {
  for (const [background, primary] of [["#ffffff", "#2563eb"], ["#fdf6e3", "#b58900"], ["#101418", "#f97316"], ["#000000", "#7c3aed"], ["#1b1030", "#e11d48"], ["#e8f5e9", "#a7f3d0"]] as const) {
    for (const mode of [0, 1] as const) {
      const start = withColor(withColor({ colors }, "colors", "background", mode, hexToOklch(background)), "colors", "primary", mode, hexToOklch(primary));
      const made = deriveColors(start, mode);
      expect(made.colors.background![mode]).toBe(hexToOklch(background));
      // O botão é escolha da pessoa: gerar não o muda, e arrumar, sim.
      expect(made.colors.primary![mode]).toBe(hexToOklch(primary));
      expect(made.colors.border![1 - mode]).toBe(colors.border![1 - mode]);
      const low = (theme: typeof made) => themeProblems(theme).filter((one) => one.mode === mode).map(({ name }) => name);
      expect(low(made).filter((name) => !["primary", "primary-foreground"].includes(name)), background).toEqual([]);
      expect(low(fixContrast(made)), background).toEqual([]);
    }
  }
  const good = { colors: { ...fixContrast(deriveColors(deriveColors({ colors }, 0), 1)).colors }, ...PALETTES.nord };
  const fixed = fixContrast(good);
  expect(themeProblems(fixed)).toEqual([]);
  expect(fixContrast(fixed)).toBe(fixed);
});
