import { readFileSync } from "node:fs";
import { afterEach, expect, test } from "vitest";
import { ACCENTS, APPEARANCE, applyAppearance, DEFAULT_SETTINGS, fontName, INSTALLED_FONTS, PRESETS, saveUserSettings } from "./user-settings";

// O vitest roda com a raiz em `app/`.
const script = readFileSync("public/appearance.js", "utf8");
const root = document.documentElement;
const boot = () => new Function(script)();
const attributes = () =>
  Object.fromEntries(root.getAttributeNames().filter((n) => n.startsWith("data-av-")).map((n) => [n, root.getAttribute(n)]));

afterEach(() => {
  localStorage.clear();
  for (const name of Object.keys(APPEARANCE)) root.removeAttribute(name);
  for (const name of Object.keys(INSTALLED_FONTS)) root.style.removeProperty(name);
  root.removeAttribute("data-av-main-tone");
  root.style.removeProperty("--av-main-bg");
});
const installed = () => Object.fromEntries(Object.keys(INSTALLED_FONTS).map((name) => [name, root.style.getPropertyValue(name)]));

test("o script de abertura põe os mesmos atributos que o app", () => {
  const settings = {
    ...DEFAULT_SETTINGS,
    theme: "dark", preset: PRESETS[3], titleFont: "overpass", figureFont: "dseg", accent: ACCENTS[4], accentPlaces: ["chrome", "blocks"],
    mainSurface: "custom", mainSurfaceColor: "#1b263b",
    shape: "relief", fontSize: "lg", density: "compact",
    radius: "md", reduceMotion: "always", codeFontSize: "15", textAnimation: "blur",
    uiFont: "custom", uiFontName: "Anthropic Sans", textFont: "source-serif", textFontName: "", codeFont: "custom", codeFontName: "JetBrainsMono Nerd Font",
  } as const;
  const undo = applyAppearance(root, settings);
  const applied = attributes();
  const fonts = installed();
  expect(fonts).toEqual({ "--av-installed-ui": '"Anthropic Sans"', "--av-installed-text": "", "--av-installed-code": '"JetBrainsMono Nerd Font"' });
  // Lista vira palavras separadas por espaço, para o CSS achar cada uma com `~=`.
  expect(applied["data-av-accent-places"]).toBe("chrome blocks");
  expect(applied["data-av-main-surface"]).toBe("custom");
  expect(applied["data-av-main-tone"]).toBe("dark");
  expect(root.style.getPropertyValue("--av-main-bg")).toBe("#1b263b");
  undo();
  expect(attributes()).toEqual({});
  expect(Object.values(installed()).every((v) => v === "")).toBe(true);
  expect(root.style.getPropertyValue("--av-main-bg")).toBe("");

  saveUserSettings(settings);
  boot();
  expect(attributes()).toEqual(applied);
  expect(installed()).toEqual(fonts);
  expect(root.style.getPropertyValue("--av-main-bg")).toBe("#1b263b");
});

test("o nome da fonte instalada só passa com letras, números, espaço, ponto, hífen e sublinhado", () => {
  expect(fontName("  Anthropic   Serif ")).toBe("Anthropic Serif");
  expect(fontName("Fira_Code-Retina 2.0")).toBe("Fira_Code-Retina 2.0");
  for (const bad of ['Arial"; background: red', "a{b}", "x".repeat(61), 3, null]) expect(fontName(bad)).toBe("");
  saveUserSettings({ ...DEFAULT_SETTINGS, uiFont: "custom", uiFontName: 'x"; color: red' });
  boot();
  expect(root.style.getPropertyValue("--av-installed-ui")).toBe("");
});

test.each([[null], ["{"], ["null"], ["[]"], ['{"theme":1,"preset":null}']])(
  "sem preferência legível (%s), o script deixa o padrão do CSS",
  (saved) => {
    if (saved !== null) localStorage.setItem("av.settings", saved);
    boot();
    expect(attributes()).toEqual({});
  },
);

test("a página carrega o script antes do app e fora de módulo", () => {
  const html = readFileSync("index.html", "utf8");
  const head = html.slice(0, html.indexOf("</head>"));
  expect(head).toContain('<script src="/appearance.js"></script>');
});
