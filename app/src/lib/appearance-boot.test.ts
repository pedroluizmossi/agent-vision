import { readFileSync } from "node:fs";
import { afterEach, expect, test } from "vitest";
import { BOOT_THEME, saveBootTheme, themeCss, THEME_VARS, type ThemeColors } from "./package-themes";
import { ACCENTS, APPEARANCE, applyAppearance, DEFAULT_SETTINGS, fontName, FONT_FAMILIES, FONT_ROLES, parseUserSettings, INSTALLED_FONTS, PRESETS, saveUserSettings } from "./user-settings";

// O vitest roda com a raiz em `app/`.
const script = readFileSync("public/appearance.js", "utf8");
const root = document.documentElement;
const boot = () => new Function(script)();
const attributes = () =>
  Object.fromEntries(root.getAttributeNames().filter((n) => n.startsWith("data-av-")).map((n) => [n, root.getAttribute(n)]));

afterEach(() => {
  localStorage.clear();
  for (const name of Object.keys(APPEARANCE)) root.removeAttribute(name);
  for (const role of FONT_ROLES) root.style.removeProperty(`--av-choice-${role}`);
  for (const name of Object.keys(INSTALLED_FONTS)) root.style.removeProperty(name);
  root.removeAttribute("data-av-main-tone");
  root.style.removeProperty("--av-main-bg");
});
const installed = () => Object.fromEntries(Object.keys(INSTALLED_FONTS).map((name) => [name, root.style.getPropertyValue(name)]));

test("o script de abertura põe os mesmos atributos que o app", () => {
  const settings = {
    ...DEFAULT_SETTINGS,
    glassBackdrop: "solid", glassBlur: "low", glassDepth: "high", glassShine: "off", glassTransparency: "high",
    theme: "dark", preset: PRESETS[3], titleFont: "overpass", figureFont: "dseg", titleFontName: "Arial", figureFontName: "Verdana", accent: ACCENTS[4], accentPlaces: ["chrome", "blocks"],
    mainSurface: "custom", mainSurfaceColor: "#1b263b",
    shape: "relief", fontSize: "lg", density: "compact",
    radius: "md", reduceMotion: "always", codeFontSize: "15", textAnimation: "blur",
    uiFont: "custom", uiFontName: "Anthropic Sans", textFont: "source-serif", textFontName: "", codeFont: "custom", codeFontName: "JetBrainsMono Nerd Font",
  } as const;
  const undo = applyAppearance(root, settings);
  const applied = attributes();
  const choices = () => FONT_ROLES.map((role) => root.style.getPropertyValue(`--av-choice-${role}`));
  const appliedChoices = choices();
  const fonts = installed();
  expect(fonts).toEqual({ "--av-installed-title": '"Arial"', "--av-installed-figure": '"Verdana"', "--av-installed-ui": '"Anthropic Sans"', "--av-installed-text": "", "--av-installed-code": '"JetBrainsMono Nerd Font"' });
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
  expect(choices()).toEqual(appliedChoices);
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

test("todas as famílias são aceitas nos cinco usos e têm uma definição visual", () => {
  const css = readFileSync("src/styles/fonts.css", "utf8");
  for (const family of FONT_FAMILIES) {
    const settings = parseUserSettings(Object.fromEntries(FONT_ROLES.map((role) => [`${role}Font`, family])));
    for (const role of FONT_ROLES) {
      expect(settings[`${role}Font`]).toBe(family);
      expect(css).toContain(family === "custom" ? `--av-installed-${role}` : `--av-family-${family}:`);
    }
  }
});

test("as janelas seguem o tema por padrão: só o vidro separa sem o usuário pedir", () => {
  expect(DEFAULT_SETTINGS.panes).toBe("theme");
  expect(DEFAULT_SETTINGS.paneGap).toBe("theme");
  expect(parseUserSettings({ panes: "separated", paneGap: "12" })).toMatchObject({ panes: "separated", paneGap: "12" });
  expect(parseUserSettings({ panes: "grudadas", paneGap: "5" })).toMatchObject({ panes: "theme", paneGap: "theme" });
  // Fora do vidro, a moldura e o espaço só entram com "Separadas"; no vidro, com qualquer escolha menos "Coladas".
  const css = readFileSync("src/index.css", "utf8");
  expect(css).toContain(':root[data-av-panes="separated"]:not([data-av-preset^="glass"]),\n:root:not([data-av-panes="joined"])[data-av-preset="glass"] {');
  expect(css).not.toContain(':root:not([data-av-panes="joined"]):not([data-av-preset^="glass"])');
});

const themeColors: ThemeColors = Object.fromEntries(Object.keys(THEME_VARS).map((name, i) => [name, [`oklch(0.9${i} 0.01 240)`, `oklch(0.2${i} 0.02 250)`]]));
const themeRule = () => document.getElementById("av-package-themes")?.textContent;

test("o tema da loja em uso entra antes da pintura, com as mesmas cores que o app põe", () => {
  const id = "pkg:snow-theme/snow";
  saveUserSettings({ ...DEFAULT_SETTINGS, preset: id });
  saveBootTheme({ id, colors: themeColors });
  boot();
  expect(root.getAttribute("data-av-preset")).toBe(id);
  // O app escreve também a miniatura das Configurações; as variáveis são as mesmas.
  const vars = (css: string) => /\{(.*)\}/.exec(css)![1];
  expect(themeRule()).toContain(`:root[data-av-preset="${id}"]{`);
  expect(vars(themeRule()!)).toBe(vars(themeCss([{ id, colors: themeColors }])));
  document.getElementById("av-package-themes")!.remove();
});

test.each([
  ["é de outro tema", { id: "pkg:other-theme/other", colors: themeColors }],
  ["tem uma cor que não é cor", { id: "pkg:snow-theme/snow", colors: { ...themeColors, ring: ["oklch(0 0 0)}*{color:red", "oklch(0 0 0)"] } }],
  ["está sem uma cor", { id: "pkg:snow-theme/snow", colors: {} }],
])("o script de abertura ignora o tema guardado quando ele %s", (_, theme) => {
  saveUserSettings({ ...DEFAULT_SETTINGS, preset: "pkg:snow-theme/snow" });
  localStorage.setItem(BOOT_THEME, JSON.stringify(theme));
  boot();
  expect(themeRule()).toBeUndefined();
  // O resto da aparência entra do mesmo jeito.
  expect(root.getAttribute("data-av-density")).toBe(DEFAULT_SETTINGS.density);
});
