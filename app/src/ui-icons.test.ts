import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, test } from "vitest";

// O app desktop não carrega `data:` (`img-src 'self' blob:`): um ícone do kit que fique só no CSS dele some, sem erro, só ali.
test("todo ícone que o kit desenha por CSS sai de um arquivo do app", () => {
  const kit = readFileSync(createRequire(import.meta.url).resolve("@ui-sdk/core/web.css"), "utf8");
  const app = readFileSync("src/index.css", "utf8");
  const names = [...kit.matchAll(/--ui-icon-([a-z-]+)\s*:\s*url\("data:/g)].map((found) => found[1]!);
  expect(names.length).toBeGreaterThan(5);
  // Fora das variáveis, o kit não usa mais nenhuma.
  expect(kit.match(/url\("data:/g)).toHaveLength(names.length);
  for (const name of names) {
    expect(app).toContain(`--ui-icon-${name}: url("/ui-icons/${name}.svg");`);
    expect(readFileSync(`public/ui-icons/${name}.svg`, "utf8")).toMatch(/^<svg [^]*<\/svg>\s*$/);
  }
});
