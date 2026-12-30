// Gera a folha pixelada dos mascotes de um pacote visual (`src/skins/<id>/`) a partir dos mascotes em SVG do companheiro. É um
// ponto de partida: dá para retocar o PNG à mão depois. Precisa do Playwright com o Chromium, que não é dependência do app.
//
//   node scripts/pixel-mascots.mjs pixel
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { createServer } from "vite";

const app = path.resolve(import.meta.dirname, "..");
const dir = path.join(app, "src/skins", process.argv[2] ?? "pixel");
const { size: [width, height], frames, mascots, moods, art } = JSON.parse(fs.readFileSync(path.join(dir, "skin.json"), "utf8")).mascots;
/** A cor da CLI de cada mascote em Um por CLI (`CLI_MASCOT`, `lib/companion.ts`). */
const BRAND = { cat: "#ef8d67", octopus: "#49c1ea", owl: "#f38abe", robot: "#8fb0ff" };
const ZOOM = 4;

const require = createRequire(path.join(app, "package.json"));
const { createElement } = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const { chromium } = require("playwright");
const vite = await createServer({ root: app, server: { middlewareMode: true, ws: false }, appType: "custom", logLevel: "error" });
const { Companion } = await vite.ssrLoadModule("/src/components/companion/Companion.tsx");
const css = fs.readFileSync(path.join(app, "src/styles/companion.css"), "utf8");
const cells = mascots.flatMap((mascot, row) => moods.map((mood, column) => {
  const svg = renderToStaticMarkup(createElement(Companion, { mascot, mood }));
  return `<div style="position:absolute;left:${column * 110}px;top:${row * 90}px;width:110px;height:90px;overflow:hidden;--brand:${BRAND[mascot]}">${svg}</div>`;
}));

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: moods.length * 110, height: mascots.length * 90 }, deviceScaleFactor: ZOOM });
await page.setContent(`<style>:root{color-scheme:dark;--ui-muted-foreground:#c9d3cf;--ui-background:#232c33;--ui-foreground:#f3ecd6;--ui-muted:#2b353c;--color-waiting:#66c2e4;--color-running:#60b0ff;--av-ease-out:ease-out}
body{margin:0}.av-companion{display:block;width:110px;height:90px}${css}</style>${cells.join("")}`);
const shots = [];
for (let frame = 0; frame < frames; frame++) {
  await page.evaluate((at) => {
    for (const animation of document.getAnimations()) {
      animation.pause();
      animation.currentTime = Number(animation.effect.getTiming().duration) * at * 0.99;
    }
  }, frames > 1 ? frame / (frames - 1) : 0);
  shots.push((await page.screenshot({ omitBackground: true })).toString("base64"));
}

// Cada ponto é a média da área dele, com poucos tons e um contorno escuro em volta da figura.
const sheet = await page.evaluate(async ({ shots, width, height, columns, rows }) => {
  const canvas = Object.assign(document.createElement("canvas"), { width: columns * shots.length * width, height: rows * height });
  const out = canvas.getContext("2d");
  for (const [frame, shot] of shots.entries()) {
    const image = new Image();
    image.src = `data:image/png;base64,${shot}`;
    await image.decode();
    const [cw, ch] = [image.width / columns, image.height / rows];
    for (let row = 0; row < rows; row++) for (let column = 0; column < columns; column++) {
      const small = Object.assign(document.createElement("canvas"), { width, height }).getContext("2d");
      small.imageSmoothingQuality = "high";
      small.drawImage(image, column * cw, row * ch, cw, ch, 0, 0, width, height);
      const cell = small.getImageData(0, 0, width, height);
      const solid = Array.from({ length: width * height }, (_, i) => cell.data[i * 4 + 3] > 120);
      for (let i = 0; i < solid.length; i++) {
        const x = i % width;
        const near = (x > 0 && solid[i - 1]) || (x < width - 1 && solid[i + 1]) || solid[i - width] || solid[i + width];
        for (let c = 0; c < 3; c++) cell.data[i * 4 + c] = solid[i] ? Math.min(255, Math.round(cell.data[i * 4 + c] / 20) * 20) : [27, 34, 51][c];
        cell.data[i * 4 + 3] = solid[i] || near ? 255 : 0;
      }
      out.putImageData(cell, (column * shots.length + frame) * width, row * height);
    }
  }
  return canvas.toDataURL("image/png").split(",")[1];
}, { shots, width, height, columns: moods.length, rows: mascots.length });
fs.writeFileSync(path.join(dir, art), Buffer.from(sheet, "base64"));
await browser.close();
await vite.close();
console.log(`${path.relative(app, path.join(dir, art))}: ${mascots.length} mascotes, ${moods.length} gestos, ${frames} quadros`);
process.exit(0);
