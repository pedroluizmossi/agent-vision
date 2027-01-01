import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { Companion } from "@/components/companion/Companion";
import { trimMascot } from "@/lib/app-icon";
import { MASCOTS } from "@/lib/user-settings";

/** O mascote do companheiro, sozinho num arquivo: sem a sombra do chão, com as cores que na tela vêm do CSS. */
const svg = (mascot: (typeof MASCOTS)[number]) =>
  renderToStaticMarkup(<Companion mascot={mascot} mood="working" small />)
    .replace(/^<svg[^>]*>/, '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="-12 -2 88 88">')
    .replace(/<ellipse[^>]*opacity="\.2"[^>]*><\/ellipse>/, "")
    .replace('class="av-companion-face"', `color="${mascot === "robot" ? "#4fe0c8" : "#1d2130"}"`)
    .replaceAll("var(--brand)", "#6474F0")
    .replace(/ (class|style|data-motion)="[^"]*"/g, "") + "\n";

test("o arquivo de cada mascote é o desenho do companheiro", () => {
  for (const mascot of MASCOTS) {
    const path = `public/app-icons/${mascot}.svg`;
    const wanted = svg(mascot);
    expect(wanted).not.toContain("var(");
    if (process.env.UPDATE_APP_ICONS === "1") writeFileSync(path, wanted);
    expect(existsSync(path) && readFileSync(path, "utf8"), "Rode `UPDATE_APP_ICONS=1 pnpm vitest run src/app-icon.test.tsx` na pasta app/.").toBe(wanted);
  }
});

test("o recorte do mascote tira a sombra do chão e a margem", () => {
  const [width, height] = [5, 4];
  const data = new Uint8ClampedArray(width * height * 4);
  const put = (x: number, y: number, color: number[]) => data.set(color, (y * width + x) * 4);
  put(1, 1, [200, 120, 40, 255]);
  // Um contorno escuro é do mascote, e uma asa clara e translúcida também.
  put(2, 2, [10, 10, 10, 255]);
  put(1, 2, [230, 230, 240, 120]);
  put(4, 3, [0, 0, 0, 90]);
  expect(trimMascot({ data, width, height })).toEqual({ left: 1, top: 1, width: 2, height: 2 });
  expect(data[(3 * width + 4) * 4 + 3]).toBe(0);
});
