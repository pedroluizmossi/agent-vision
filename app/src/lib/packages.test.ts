import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { InstalledPackage, PackageItem, StorePackage } from "@/api";
import { moodOn } from "./package-art";
import { isPackageItem, packageOf } from "./package-id";
import { roundedColor, themeCss, THEME_VARS, themeVars, type ThemeColors } from "./package-themes";
import { loadArt, packagesInUse, packageViews, patchFor, patchWithout } from "./packages";
import { buildMascot, SKIN_SPECS } from "./skins";
import { fitTogether } from "./store-page";
import { DEFAULT_SETTINGS, loadUserSettings, parseUserSettings, saveUserSettings } from "./user-settings";

const name = { pt: "Neve", en: "Snow" };
const colors: ThemeColors = Object.fromEntries(Object.keys(THEME_VARS).map((key) => [key, ["oklch(0.9 0.01 240)", "oklch(0.2 0.02 250)"]]));
const theme: PackageItem = { id: "snow", name, type: "theme", colors: colors as never };
const about = { version: "1.0.0", sha256: "a", name, summary: name, author: "ana", license: "MIT" };
const installed: InstalledPackage = { ...about, id: "snow-theme", items: [theme], installed_at: "2026-12-30T00:00:00Z" };
const listed: StorePackage = { ...about, id: "snow-theme", size: 10, items: [theme], needs_app: null, page: null, installed: "1.0.0", update: false };

beforeEach(() => {
  let n = 0;
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: () => `blob:${++n}`, revokeObjectURL: () => {} }));
});
afterEach(() => vi.unstubAllGlobals());

test("o nome de um item da loja só vale no formato certo", () => {
  expect(packageOf("pkg:snow-theme/snow")).toBe("snow-theme");
  for (const bad of ["snow", "pkg:snow", "pkg:Snow/x", 'pkg:a/b"]{}', "pkg:a/b/c", "pkg:../x", null, 3]) expect(isPackageItem(bad), String(bad)).toBe(false);
});

test("as preferências guardam um item da loja e recusam um malformado", () => {
  const read = (values: object) => parseUserSettings(values);
  const good = read({ preset: "pkg:snow-theme/snow", liveSkin: "pkg:space-skin/space", companion: "pkg:axolotl-mascot/axolotl", cliMascots: { codex: "pkg:axolotl-mascot/axolotl" } });
  expect(good).toMatchObject({ preset: "pkg:snow-theme/snow", liveSkin: "pkg:space-skin/space", companion: "pkg:axolotl-mascot/axolotl", cliMascots: { codex: "pkg:axolotl-mascot/axolotl" } });
  const bad = read({ preset: 'pkg:a/b"]', liveSkin: "pkg:A/b", companion: "pkg:x", cliMascots: { codex: "pkg:x" } });
  expect(bad).toMatchObject({ preset: DEFAULT_SETTINGS.preset, liveSkin: DEFAULT_SETTINGS.liveSkin, companion: DEFAULT_SETTINGS.companion, cliMascots: {} });
});

test("o sorteio guarda só mascotes que existem, e remover um pacote o tira da lista", () => {
  const read = parseUserSettings({ companion: "shuffle", companionPool: ["owl", "cat", "owl", "dragao", 3, "pkg:fox-mascot/fox"], companionEvery: "hora" });
  expect(read).toMatchObject({ companion: "shuffle", companionPool: ["owl", "pkg:cat-mascot/cat", "pkg:fox-mascot/fox"], companionEvery: "chat" });
  expect(patchWithout(read, (id) => packageOf(id) === "fox-mascot")).toEqual({ companionPool: ["owl", "pkg:cat-mascot/cat"] });
});

test("os mascotes que foram para a loja mudam de endereço, e quem usava Um por CLI fica com os mesmos", () => {
  expect(parseUserSettings({ companion: "cat", cliMascots: { codex: "fox", omp: "owl", agy: "dragao" } }))
    .toMatchObject({ companion: "pkg:cat-mascot/cat", cliMascots: { codex: "pkg:fox-mascot/fox", omp: "owl" } });
  // Em pixel art, o desenho é outro item do pacote.
  expect(parseUserSettings({ companion: "bee", liveSkin: "pixel" }).companion).toBe("pkg:bee-mascot/bee-pixel");
  const team = { claude_code: "pkg:cat-mascot/cat", codex: "pkg:fox-mascot/fox", agy: "pkg:robot-mascot/robot" };
  expect(parseUserSettings({ companion: "cli", cliMascots: { codex: "fox" } }).cliMascots).toEqual(team);
  // Só na primeira vez: depois, quem volta uma CLI para a coruja não recebe o antigo de novo.
  saveUserSettings({ ...DEFAULT_SETTINGS, companion: "cli" });
  expect(loadUserSettings()).toMatchObject({ companion: "cli", cliMascots: {} });
  localStorage.clear();
});

test("um tema só põe no CSS as variáveis dele, e uma cor fora do formato derruba o tema inteiro", () => {
  expect(Object.keys(themeVars(colors)!).sort()).toEqual(Object.values(THEME_VARS).sort());
  const css = themeCss([{ id: "pkg:snow-theme/snow", colors }]);
  expect(css).toContain(':root[data-av-preset="pkg:snow-theme/snow"],[data-av-preview="pkg:snow-theme/snow"]{--ui-background:light-dark(oklch(0.9 0.01 240), oklch(0.2 0.02 250))');
  const { ring: _ring, ...incomplete } = colors;
  for (const bad of [{ ...colors, ring: ["red", "red"] }, { ...colors, ring: ["oklch(0.9 0.01 240)", "oklch(0 0 0)}*{display:none"] }, incomplete] as ThemeColors[]) {
    expect(themeCss([{ id: "pkg:a/b", colors: bad }])).toBe("");
  }
});

test("usar um pacote muda só as preferências do que ele traz, e tirá-lo devolve o padrão", () => {
  expect(patchFor("snow-theme", [theme])).toEqual({ preset: "pkg:snow-theme/snow" });
  const settings = { ...DEFAULT_SETTINGS, preset: "pkg:snow-theme/snow", companion: "pkg:cat/cat", cliMascots: { codex: "pkg:cat/cat", omp: "owl" } } as const;
  expect(packagesInUse(settings)).toEqual(new Set(["snow-theme", "cat"]));
  expect(patchWithout(settings, (id) => packageOf(id) === "cat")).toEqual({ companion: DEFAULT_SETTINGS.companion, cliMascots: { omp: "owl" } });
  expect(patchWithout(settings, () => false)).toEqual({});
  // O pacote com ícone e tema põe os dois; a escolha de só um é da pessoa, em Configurações.
  const icon: PackageItem = { id: "owl", name, type: "icon", path: "", art: "owl.svg", theme: "snow" };
  expect(patchFor("snow-theme", [theme, icon])).toEqual({ preset: "pkg:snow-theme/snow", appIcon: "pkg:snow-theme/owl" });
  const dressed = { ...DEFAULT_SETTINGS, appIcon: "pkg:owl-icon/owl" } as const;
  expect(packagesInUse(dressed)).toEqual(new Set(["owl-icon"]));
  expect(patchWithout(dressed, () => true)).toEqual({ appIcon: "default" });
});

test("uma coleção se experimenta junta só quando os pacotes não disputam o mesmo lugar", () => {
  const view = (id: string, ...types: PackageItem["type"][]) => ({ ...packageViews([{ ...listed, id }], [], new Set())[0]!, items: types.map((type) => ({ id, name, type }) as PackageItem) });
  expect(fitTogether([view("space", "skin"), view("axolotl", "mascot")])).toBe(true);
  expect(fitTogether([view("pixel", "icon"), view("origami", "icon", "theme")])).toBe(false);
  // Um pacote com dois mascotes não disputa com ninguém.
  expect(fitTogether([view("cat", "mascot", "mascot")])).toBe(true);
  expect(fitTogether([view("todo", "plugin")])).toBe(false);
});

test("a loja junta o catálogo com o que está instalado, e o que saiu do catálogo continua na lista", () => {
  const [snow, old] = packageViews([listed], [installed, { ...installed, id: "old-theme" }], new Set(["old-theme"]));
  expect(snow).toMatchObject({ id: "snow-theme", listed: true, used: false, installed: { id: "snow-theme" } });
  expect(old).toMatchObject({ id: "old-theme", listed: false, used: true, update: false, size: null });
});

test("as imagens viram um visual e um mascote; um item que não monta fica de fora", () => {
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  const file = { mime: "image/svg+xml", data: btoa("<svg/>") };
  // Um visual da loja pode trazer só uma peça e herdar o resto de um do app.
  const base = Object.keys(SKIN_SPECS)[0]!;
  const art = loadArt({
    id: "duo", version: "1.0.0",
    items: [
      { id: "moon", name, type: "skin", path: "skin", spec: { name, base, pieces: { house: { art: "house.svg", size: [10, 20] } } } },
      { id: "axo", name, type: "mascot", path: "", spec: { art: "axo.png", size: [162, 162], frames: 2, moods: ["resting", "working"] } },
      { id: "owl", name, type: "icon", path: "skin", art: "house.svg" },
      { id: "torto", name, type: "mascot", path: "", spec: { art: "falta.png", size: [1, 1], moods: ["resting"] } },
    ],
    files: { "skin/house.svg": file, "axo.png": { mime: "image/png", data: btoa("x") } },
  });
  expect(art.skins.get("pkg:duo/moon")?.pieces.house.url).toMatch(/^blob:/);
  expect(art.skins.get("pkg:duo/moon")?.pieces.tower.url).not.toMatch(/^blob:/);
  expect(art.mascots.get("pkg:duo/axo")).toMatchObject({ width: 162, frames: 2 });
  expect(art.icons.get("pkg:duo/owl")).toMatch(/^blob:/);
  expect([...art.mascots.keys()]).toEqual(["pkg:duo/axo"]);
  expect(warn).toHaveBeenCalledTimes(1);
});

test("um mascote da loja sem um gesto trabalha ou descansa no lugar dele", () => {
  const mascot = "pkg:duo/axo";
  const look = { mascot, sheet: buildMascot(mascot, { art: "a.png", size: [1, 1], moods: ["resting", "working"] }, "blob:1"), pending: false } as const;
  expect(["thinking", "asking", "failed", "stalled", "working"].map((mood) => moodOn(look, mood as never))).toEqual(["working", "working", "resting", "resting", "working"]);
});

test("uma cor exportada sai com a precisão e o formato que a loja aceita", () => {
  expect(roundedColor("oklch(0.96849 0.00912 240.04)")).toBe("oklch(0.968 0.009 240)");
  expect(roundedColor("oklch(1 0 none)")).toBe("oklch(1 0 0)");
  expect(roundedColor("oklch(0.5 0.1 20 / 0.6)")).toBe("oklch(0.5 0.1 20)");
});
