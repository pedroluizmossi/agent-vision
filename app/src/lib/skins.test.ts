import fs from "node:fs";
import path from "node:path";
import { describe, expect, test } from "vitest";
import { buildSkin, DEFAULT_SKIN, PIECES, SKIN_SPECS, skinOf, SKINS, terrainFor, type PieceSpec, type SkinSpec, type Spot } from "@/lib/skins";

const DIR = path.resolve(import.meta.dirname, "../skins");

/** A medida da imagem inteira, com todos os quadros lado a lado. */
function measure(file: string): [number, number] {
  const data = fs.readFileSync(file);
  if (file.endsWith(".png")) return [data.readUInt32BE(16), data.readUInt32BE(20)];
  const box = /viewBox="0 0 ([\d.]+) ([\d.]+)"/.exec(data.toString("utf8"));
  if (!box) throw new Error(`${file} sem viewBox a partir de 0 0`);
  return [Number(box[1]), Number(box[2])];
}

describe.each(SKINS)("pacote %s", (id) => {
  const spec: SkinSpec = SKIN_SPECS[id]!;
  const pieces: [string, PieceSpec][] = [
    ...(spec.home ? [["home", spec.home] as [string, PieceSpec]] : []),
    ...(spec.terrains ?? []).map((terrain, i): [string, PieceSpec] => [`terrains[${i}]`, terrain]),
    ...Object.entries(spec.pieces ?? {}),
  ];
  const density = spec.density ?? 1;
  const inside = ([x, y]: Spot, [width, height]: Spot) => x >= 0 && y >= 0 && x <= width && y <= height;

  test("tem nome nos dois idiomas, e nenhuma peça falta", () => {
    expect(spec.name.en && spec.name.pt).toBeTruthy();
    const skin = skinOf(id);
    for (const name of PIECES) expect(skin.pieces[name].url, name).toBeTruthy();
    expect(Object.keys(spec.pieces ?? {}).filter((name) => !(PIECES as readonly string[]).includes(name))).toEqual([]);
  });

  test("cada arte tem a medida que o manifesto diz, vezes os quadros e a densidade", () => {
    for (const [name, piece] of pieces) {
      for (const art of [piece.art, piece.night].filter((file) => file != null)) {
        expect(measure(path.join(DIR, id, art)), `${name}: ${art}`).toEqual([piece.size[0] * (piece.frames ?? 1) * density, piece.size[1] * density]);
      }
    }
    if (spec.mascots) {
      const { art, size, frames = 1, mascots, moods } = spec.mascots;
      expect(measure(path.join(DIR, id, art)), art).toEqual([size[0] * frames * moods.length * density, size[1] * mascots.length * density]);
    }
  });

  test("lugares, pés e luzes caem dentro da arte", () => {
    for (const [name, piece] of pieces) {
      const { spots = [], places = {} } = piece as Partial<{ spots: Spot[]; places: Record<string, Spot> }>;
      const points = Object.entries({ ...places, ...Object.fromEntries([...spots, ...(piece.seats ?? [])].map((spot, i) => [`lugar ${i + 1}`, spot])), ...(piece.foot && { foot: piece.foot }), ...(piece.light && { light: piece.light }) });
      for (const [what, point] of points) expect(inside(point, piece.size), `${name}, ${what}: ${point.join(", ")}`).toBe(true);
    }
  });

  test("os terrenos vão do menor para o maior", () => {
    const sizes = skinOf(id).terrains.map((terrain) => terrain.spots.length);
    expect(sizes).toEqual([...sizes].sort((a, b) => a - b));
    expect(sizes[0]).toBeGreaterThan(0);
  });
});

test("o que falta vem da base, com a escala dela; sem base, o erro diz o que falta", () => {
  const island = SKIN_SPECS[DEFAULT_SKIN]!;
  const art = { "island/x": "", ...Object.fromEntries(fs.readdirSync(path.join(DIR, "island")).map((file) => [`island/${file}`, `/island/${file}`])), "novo/casa.png": "/novo/casa.png" };
  const novo: SkinSpec = { name: { en: "New", pt: "Novo" }, base: "island", scale: 4, density: 2, pixelated: true, pieces: { house: { art: "casa.png", size: [20, 20] } } };
  const skin = buildSkin("novo", { island, novo }, art);
  expect(skin.pieces.house).toMatchObject({ url: "/novo/casa.png", width: 80, foot: [40, 80], pixelated: true, dense: true });
  expect(skin.pieces.tower).toMatchObject({ url: "/island/tower.svg", scale: 1, pixelated: false, dense: false });
  expect(skin.mascots).toBeNull();
  expect(() => buildSkin("novo", { novo: { ...novo, base: undefined } }, art)).toThrow("não tem sea");
  expect(() => buildSkin("novo", { novo: { ...novo, base: "novo" } }, art)).toThrow("em círculo");
  expect(() => buildSkin("novo", { island, novo: { ...novo, pieces: { house: { art: "sumiu.png", size: [1, 1] } } } }, art)).toThrow("falta a arte novo/sumiu.png");
});

test("o terreno é o menor em que a equipe cabe, e um pacote que sumiu cai no padrão", () => {
  const skin = skinOf(DEFAULT_SKIN);
  expect(terrainFor(skin, 1)).toBe(skin.terrains[0]);
  expect(terrainFor(skin, 3)).toBe(skin.terrains[1]);
  expect(terrainFor(skin, 99)).toBe(skin.terrains.at(-1));
  expect(skinOf("nao-existe").id).toBe(DEFAULT_SKIN);
});
