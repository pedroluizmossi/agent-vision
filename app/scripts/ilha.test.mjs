import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { DIR, draw, onGround, PLANTS, spec } from "./ilha.mjs";

test("os SVG da Ilha são os que o gerador desenha", () => {
  const files = draw();
  expect([...files.keys()].sort()).toEqual(readdirSync(DIR).filter((name) => name.endsWith(".svg")).sort());
  // Mudou o desenho? Rode `node scripts/ilha.mjs` em `app/`. Não edite o SVG à mão.
  expect([...files].filter(([name, body]) => readFileSync(join(DIR, name), "utf8") !== body).map(([name]) => name)).toEqual([]);
});

test("ninguém pisa fora do chão, e as plantas nascem nele", () => {
  for (const { art, spots } of spec.terrains) expect(spots.filter((spot) => !onGround(art, spot, 20)), art).toEqual([]);
  for (const [name, plants] of Object.entries(PLANTS)) expect(plants.filter((plant) => !onGround(name, plant)), name).toEqual([]);
  expect(Object.values(spec.home.places).filter((place) => !onGround("home.svg", place, 20))).toEqual([]);
});
