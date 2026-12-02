import { readFileSync } from "node:fs";
import { afterEach, expect, test } from "vitest";
import { ACCENTS, APPEARANCE, applyAppearance, DEFAULT_SETTINGS, PRESETS, saveUserSettings } from "./user-settings";

// O vitest roda com a raiz em `app/`.
const script = readFileSync("public/appearance.js", "utf8");
const root = document.documentElement;
const boot = () => new Function(script)();
const attributes = () =>
  Object.fromEntries(root.getAttributeNames().filter((n) => n.startsWith("data-av-")).map((n) => [n, root.getAttribute(n)]));

afterEach(() => {
  localStorage.clear();
  for (const name of Object.keys(APPEARANCE)) root.removeAttribute(name);
});

test("o script de abertura põe os mesmos atributos que o app", () => {
  const settings = {
    ...DEFAULT_SETTINGS,
    theme: "dark", preset: PRESETS[3], titleFont: "overpass", figureFont: "dseg", accent: ACCENTS[4], accentPlaces: ["chrome", "blocks"], shape: "relief", fontSize: "lg", density: "compact",
    radius: "md", reduceMotion: "always", codeFontSize: "15", textAnimation: "blur",
  } as const;
  const undo = applyAppearance(root, settings);
  const applied = attributes();
  // Lista vira palavras separadas por espaço, para o CSS achar cada uma com `~=`.
  expect(applied["data-av-accent-places"]).toBe("chrome blocks");
  undo();
  expect(attributes()).toEqual({});

  saveUserSettings(settings);
  boot();
  expect(attributes()).toEqual(applied);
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
