import fs from "node:fs";
import path from "node:path";
import { expect, test } from "vitest";

/** Classes que dão altura à caixa animada mesmo com `height: 0` (padding, borda) ou somem de uma vez (margem). */
const VERTICAL = /^-?(?:[pm][ytb]?-|space-y-|border$|border-[ytb](?:-|$))/;

function sources(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) return sources(file);
    return entry.name.endsWith(".tsx") && !entry.name.includes(".test.") ? [file] : [];
  });
}

test("a caixa animada dos recolhíveis não tem padding, margem nem borda vertical", () => {
  const panels = sources(import.meta.dirname).flatMap((file) =>
    [...fs.readFileSync(file, "utf8").matchAll(/<CollapsiblePanel\b([^>]*)>/g)].map((match) => ({ file: path.basename(file), attrs: match[1]! })));
  expect(panels.length).toBeGreaterThan(20);
  const bad = panels.filter(({ attrs }) => (attrs.match(/[\w:./[\]-]+/g) ?? []).some((name) => VERTICAL.test(name.split(":").at(-1)!)));
  expect(bad).toEqual([]);
});
